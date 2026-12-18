//! Lightweight GGUF header reader, local model discovery and formatting helpers.
//!
//! Only the header, metadata values and tensor descriptors are read; tensor data is never
//! touched, so scanning a folder of multi-gigabyte models is fast.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub path: String,
    pub name: String,
    pub arch: String,
    pub quant: String,
    pub size_bytes: u64,
    pub params: u64,
    pub ctx_len: u64,
    pub has_vision: bool,
    pub sharded: bool,
    /// Number of K elements in the KV cache per token across all attention layers (f16-agnostic;
    /// multiply by the cache element size and context length to estimate KV memory).
    pub kv_k_per_token: u64,
    /// Number of V elements in the KV cache per token across all attention layers.
    pub kv_v_per_token: u64,
    /// Number of transformer blocks (used for hybrid/GPU heuristics).
    pub layer_count: u64,
    /// True for Mixture-of-Experts models (`expert_count > 0` in GGUF metadata).
    pub is_moe: bool,
}

impl ModelInfo {
    pub fn file_name(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.clone())
    }
}

#[derive(Default, Debug)]
struct HeaderInfo {
    name: String,
    arch: String,
    file_type: Option<u32>,
    ctx_len: u64,
    params: u64,
    has_vision: bool,
    has_audio: bool,
    block_count: u64,
    head_count: u64,
    head_count_kv: u64,
    head_count_kv_sum: Option<u64>,
    key_length: u64,
    value_length: u64,
    embedding_length: u64,
    full_attention_interval: u64,
    expert_count: u64,
    kv_k_per_token: u64,
    kv_v_per_token: u64,
}

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

struct Reader {
    inner: Box<dyn ReadSeek>,
    pos: u64,
    len: u64,
}

impl Reader {
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open: {e}"))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Self {
            inner: Box::new(BufReader::with_capacity(128 * 1024, file)),
            pos: 0,
            len,
        })
    }

    fn from_bytes(bytes: &[u8]) -> Self {
        Self {
            inner: Box::new(Cursor::new(bytes.to_vec())),
            pos: 0,
            len: bytes.len() as u64,
        }
    }

    fn remaining(&self) -> u64 {
        self.len.saturating_sub(self.pos)
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), String> {
        if buf.len() as u64 > self.remaining() {
            return Err("unexpected end of file".into());
        }
        self.inner
            .read_exact(buf)
            .map_err(|e| format!("read: {e}"))?;
        self.pos += buf.len() as u64;
        Ok(())
    }

    fn skip(&mut self, n: u64) -> Result<(), String> {
        if n > self.remaining() {
            return Err("skip past end of file".into());
        }
        self.inner
            .seek(SeekFrom::Current(n as i64))
            .map_err(|e| format!("seek: {e}"))?;
        self.pos += n;
        Ok(())
    }

    fn u8(&mut self) -> Result<u8, String> {
        let mut b = [0u8; 1];
        self.read_exact(&mut b)?;
        Ok(b[0])
    }

    fn u16(&mut self) -> Result<u16, String> {
        let mut b = [0u8; 2];
        self.read_exact(&mut b)?;
        Ok(u16::from_le_bytes(b))
    }

    fn u32(&mut self) -> Result<u32, String> {
        let mut b = [0u8; 4];
        self.read_exact(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let mut b = [0u8; 8];
        self.read_exact(&mut b)?;
        Ok(u64::from_le_bytes(b))
    }

    fn i8(&mut self) -> Result<i8, String> {
        Ok(self.u8()? as i8)
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }

    fn i64(&mut self) -> Result<i64, String> {
        Ok(self.u64()? as i64)
    }

    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(self.u64()?))
    }

    fn string(&mut self) -> Result<String, String> {
        let len = self.u64()?;
        if len > 64 * 1024 * 1024 {
            return Err("string too large".into());
        }
        let mut buf = vec![0u8; len as usize];
        self.read_exact(&mut buf)?;
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }

    fn skip_string(&mut self) -> Result<(), String> {
        let len = self.u64()?;
        self.skip(len)
    }

    fn numeric(&mut self, ty: u32) -> Result<u64, String> {
        Ok(match ty {
            0 | 7 => self.u8()? as u64,
            2 => self.u16()? as u64,
            4 => self.u32()? as u64,
            10 => self.u64()?,
            1 => self.i8()? as i64 as u64,
            3 => self.i16()? as i64 as u64,
            5 => self.i32()? as i64 as u64,
            11 => self.i64()? as u64,
            6 => self.f32()? as u64,
            12 => self.f64()? as u64,
            _ => return Err(format!("unknown gguf value type {ty}")),
        })
    }
}

fn read_header(path: &Path) -> Result<HeaderInfo, String> {
    let mut r = Reader::open(path)?;
    read_header_from(&mut r, true, false)
}

/// KV-cache metadata needed to estimate memory use for a model before downloading it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KvCacheInfo {
    pub ctx_len: u64,
    pub kv_k_per_token: u64,
    pub kv_v_per_token: u64,
    pub layer_count: u64,
}

/// Parse as much metadata as is present in a prefix of a GGUF file. Returns `None` unless the
/// essential architecture/KV keys were found. Used to inspect remote models over a short Range
/// request (tokenizer arrays and tensor data usually come last).
pub fn parse_kv_meta_prefix(bytes: &[u8]) -> Option<KvCacheInfo> {
    let mut r = Reader::from_bytes(bytes);
    let info = read_header_from(&mut r, false, true).ok()?;
    if info.kv_k_per_token == 0 || info.kv_v_per_token == 0 {
        return None;
    }
    Some(KvCacheInfo {
        ctx_len: info.ctx_len,
        kv_k_per_token: info.kv_k_per_token,
        kv_v_per_token: info.kv_v_per_token,
        layer_count: info.block_count,
    })
}

fn read_header_from(
    r: &mut Reader,
    parse_tensors: bool,
    allow_truncated: bool,
) -> Result<HeaderInfo, String> {
    let magic = r.u32()?;
    if magic != 0x4655_4747 {
        return Err("not a GGUF file".into());
    }
    let version = r.u32()?;
    if version != 2 && version != 3 {
        return Err(format!("unsupported GGUF version {version}"));
    }
    let tensor_count = r.u64()?;
    let kv_count = r.u64()?;
    if tensor_count > 50_000_000 || kv_count > 5_000_000 {
        return Err("implausible GGUF header".into());
    }
    let mut info = HeaderInfo::default();
    let mut vision_keys = false;

    for _ in 0..kv_count {
        match read_kv_entry(r, &mut info, &mut vision_keys) {
            Ok(()) => {}
            Err(err) if allow_truncated && err == "unexpected end of file" => break,
            Err(err) => return Err(err),
        }
    }
    compute_kv_meta(&mut info);

    if parse_tensors {
        // Tensor descriptors: name, n_dims, dims[], ggml_type, offset.
        let mut params: u64 = 0;
        for _ in 0..tensor_count {
            let _name = r.string()?;
            let n_dims = r.u32()?;
            if n_dims > 8 {
                return Err("invalid tensor rank".into());
            }
            let mut elems: u64 = 1;
            for _ in 0..n_dims {
                let d = r.u64()?;
                elems = elems.saturating_mul(d.max(1));
            }
            let _ggml_type = r.u32()?;
            let _offset = r.u64()?;
            params = params.saturating_add(elems);
        }
        info.params = params;
    }
    info.has_vision = vision_keys
        && (info.arch == "clip"
            || info.arch.starts_with("qwen")
            || info.arch.starts_with("llama")
            || info.arch.starts_with("gemma")
            || info.arch.starts_with("mistral")
            || info.arch.is_empty());
    info.has_audio = info.arch == "whisper" || info.arch.contains("audio");
    Ok(info)
}

fn read_kv_entry(
    r: &mut Reader,
    info: &mut HeaderInfo,
    vision_keys: &mut bool,
) -> Result<(), String> {
    let key = r.string()?;
    let ty = r.u32()?;
    match ty {
        8 => {
            let s = r.string()?;
            match key.as_str() {
                "general.name" | "general.basename" => {
                    if info.name.is_empty() || key == "general.name" {
                        info.name = s;
                    }
                }
                "general.architecture" => info.arch = s,
                _ => {
                    if key.ends_with(".context_length") {
                        if let Ok(v) = s.parse::<u64>() {
                            info.ctx_len = info.ctx_len.max(v);
                        }
                    }
                    if key.starts_with("clip.") || key.contains("vision") {
                        *vision_keys = true;
                    }
                }
            }
        }
        9 => {
            let elem_ty = r.u32()?;
            let count = r.u64()?;
            if count > 100_000_000 {
                return Err("implausible array length".into());
            }
            let is_kv_heads = key.ends_with(".attention.head_count_kv") && !key.starts_with("clip.");
            let is_float = elem_ty == 6 || elem_ty == 12;
            if elem_ty == 8 {
                for _ in 0..count {
                    r.skip_string()?;
                }
            } else if is_kv_heads && !is_float {
                // Some architectures store per-layer KV head counts instead of a scalar.
                let mut sum = 0u64;
                for _ in 0..count {
                    sum = sum.saturating_add(r.numeric(elem_ty)?);
                }
                info.head_count_kv_sum = Some(sum);
            } else {
                let size = match elem_ty {
                    0 | 1 | 7 => 1u64,
                    2 | 3 => 2,
                    4 | 5 | 6 => 4,
                    10 | 11 | 12 => 8,
                    _ => return Err(format!("unknown array element type {elem_ty}")),
                };
                r.skip(count.checked_mul(size).ok_or("array too large")?)?;
            }
        }
        _ => {
            let is_ctx = key.ends_with(".context_length");
            let numeric_u = r.numeric(ty)?;
            if key == "general.file_type" {
                info.file_type = Some(numeric_u as u32);
            }
            if is_ctx && ty != 6 && ty != 12 {
                info.ctx_len = info.ctx_len.max(numeric_u);
            }
            if ty != 6 && ty != 12 && !key.starts_with("clip.") {
                let arch_prefix = format!("{}.", info.arch);
                if arch_prefix.len() > 1 && key.starts_with(&arch_prefix) {
                    match key.as_str() {
                        _ if key.ends_with(".block_count") => info.block_count = numeric_u,
                        _ if key.ends_with(".attention.head_count") => info.head_count = numeric_u,
                        _ if key.ends_with(".attention.head_count_kv") => {
                            info.head_count_kv = numeric_u
                        }
                        _ if key.ends_with(".attention.key_length") => info.key_length = numeric_u,
                        _ if key.ends_with(".attention.value_length") => {
                            info.value_length = numeric_u
                        }
                        _ if key.ends_with(".embedding_length") => {
                            info.embedding_length = numeric_u
                        }
                        _ if key.ends_with(".full_attention_interval") => {
                            info.full_attention_interval = numeric_u
                        }
                        _ if key.ends_with(".expert_count") => info.expert_count = numeric_u,
                        _ => {}
                    }
                }
            }
            if key.starts_with("clip.") || key.contains("vision") {
                *vision_keys = true;
            }
        }
    }
    Ok(())
}

fn compute_kv_meta(info: &mut HeaderInfo) {
    // Estimate KV-cache size per token for the default f16 cache. Hybrid architectures
    // (e.g. qwen35 with full_attention_interval > 1) only keep a KV cache for the full
    // attention layers; the rest are SSM/recurrent layers with constant-size state.
    let interval = if info.full_attention_interval > 1 {
        info.full_attention_interval
    } else {
        1
    };
    let attn_layers = if info.block_count > 0 {
        if interval > 1 {
            info.block_count / interval
        } else {
            info.block_count
        }
    } else {
        0
    };
    let head_dim = if info.embedding_length > 0 && info.head_count > 0 {
        info.embedding_length / info.head_count
    } else {
        0
    };
    let key_len = if info.key_length > 0 {
        info.key_length
    } else {
        head_dim
    };
    let value_len = if info.value_length > 0 {
        info.value_length
    } else {
        head_dim
    };
    let kv_heads_total = if let Some(sum) = info.head_count_kv_sum {
        sum
    } else {
        let heads = if info.head_count_kv > 0 {
            info.head_count_kv
        } else {
            info.head_count
        };
        attn_layers.saturating_mul(heads)
    };
    info.kv_k_per_token = kv_heads_total.saturating_mul(key_len);
    info.kv_v_per_token = kv_heads_total.saturating_mul(value_len);
}

fn file_type_name(ft: u32) -> &'static str {
    match ft {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        38 => "MXFP4",
        39 => "NVFP4",
        41 => "Q1_0_G128",
        42 => "FP8",
        135 => "Q6_0",
        136 => "IQ1_BN",
        137 => "IQ2_BN",
        138 => "IQ2_K",
        139 => "IQ3_K",
        140 => "IQ4_K",
        141 => "IQ5_K",
        142 => "IQ6_K",
        145 => "IQ4_KS",
        146 => "IQ3_KL",
        147 => "IQ2_KS",
        148 => "IQ4_KSS",
        157 => "PQ2_0",
        158 => "PTQ1_0",
        _ => "GGUF",
    }
}

const QUANT_TOKENS: &[&str] = &[
    "IQ4_KSS",
    "Q1_0_G128_R8",
    "PQ2_0_R8",
    "IQ2_XXS",
    "IQ3_XXS",
    "IQ4_NL_8_8",
    "IQ4_NL_4_8",
    "IQ4_NL_4_4",
    "IQ1_S",
    "IQ1_M",
    "IQ2_XS",
    "IQ2_S",
    "IQ2_M",
    "IQ3_XS",
    "IQ3_S",
    "IQ3_M",
    "IQ4_XS",
    "IQ4_NL",
    "IQ4_K",
    "IQ5_K",
    "IQ6_K",
    "Q4_K_M",
    "Q4_K_S",
    "Q5_K_M",
    "Q5_K_S",
    "Q6_K",
    "Q3_K_M",
    "Q3_K_S",
    "Q3_K_L",
    "Q2_K_L",
    "Q2_K_S",
    "Q2_K",
    "Q8_0",
    "Q6_0",
    "Q5_1",
    "Q5_0",
    "Q4_1",
    "Q4_0",
    "MXFP4",
    "NVFP4",
    "BF16",
    "F16",
    "F32",
    "FP8",
    "TQ1_0",
    "TQ2_0",
];

/// Best-effort quantisation tag extracted from a file name (e.g. "Qwen3-8B-Q4_K_M.gguf" -> "Q4_K_M").
pub fn quant_from_filename(name: &str) -> Option<String> {
    let upper = name.to_uppercase();
    for token in QUANT_TOKENS {
        if upper.contains(token) {
            // Avoid matching "Q4_0" inside a longer token like "Q4_0_4_4" incorrectly:
            // the longer variants are listed first, so this is a reasonable match.
            return Some((*token).to_string());
        }
    }
    None
}

fn is_mmproj_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("mmproj") || lower.contains("projector")
}

/// Parse shard suffix "-00001-of-00004" from a file stem.
fn shard_parts(stem: &str) -> Option<(String, u32, u32)> {
    let parts: Vec<&str> = stem.split('-').collect();
    if parts.len() < 4 {
        return None;
    }
    let n = parts.len();
    if parts[n - 2] != "of" {
        return None;
    }
    let idx: u32 = parts[n - 3].parse().ok()?;
    let total: u32 = parts[n - 1].parse().ok()?;
    if total <= 1 || idx == 0 || idx > total {
        return None;
    }
    let prefix = parts[..n - 3].join("-");
    Some((prefix, idx, total))
}

/// Resolve any shard of a split GGUF model to its first shard.
///
/// llama.cpp refuses to load non-first shards ("model must be loaded with the first split"),
/// so paths chosen manually or restored from an old config are normalised here. Returns the
/// original path when it is not a shard, is already the first shard, or the first shard file
/// cannot be found next to it.
pub fn first_shard_path(path: &Path) -> PathBuf {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return path.to_path_buf();
    };
    let Some((prefix, idx, total)) = shard_parts(stem) else {
        return path.to_path_buf();
    };
    if idx == 1 {
        return path.to_path_buf();
    }
    let Some(parent) = path.parent() else {
        return path.to_path_buf();
    };
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(s) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some((other_prefix, other_idx, other_total)) = shard_parts(s)
                && other_idx == 1
                && other_total == total
                && other_prefix.eq_ignore_ascii_case(&prefix)
            {
                return p;
            }
        }
    }
    path.to_path_buf()
}

fn collect_gguf(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.filter_map(|e| e.ok()) {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            let skip = entry
                .file_name()
                .to_str()
                .is_some_and(|n| matches!(n, ".git" | "target" | "node_modules" | ".cache"));
            if !skip {
                collect_gguf(&path, depth - 1, out);
            }
        } else if ft.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if lower.ends_with(".gguf") && !is_mmproj_name(&name) {
                out.push(path);
            }
        }
    }
}

fn build_model(path: &Path, name_override: Option<String>) -> Option<ModelInfo> {
    let header = read_header(path).ok()?;
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.clone());
    let clean_stem = if let Some((prefix, _, _)) = shard_parts(&stem) {
        prefix
    } else {
        stem
    };
    let name = name_override
        .or_else(|| {
            if header.name.trim().is_empty() {
                None
            } else {
                Some(header.name.trim().to_string())
            }
        })
        .unwrap_or(clean_stem);
    let quant = quant_from_filename(&file_name).unwrap_or_else(|| {
        header
            .file_type
            .map(file_type_name)
            .unwrap_or("GGUF")
            .to_string()
    });
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Some(ModelInfo {
        path: path.to_string_lossy().into_owned(),
        name,
        arch: if header.arch.is_empty() {
            "?".into()
        } else {
            header.arch
        },
        quant,
        size_bytes: size,
        params: header.params,
        ctx_len: header.ctx_len,
        has_vision: header.has_vision || header.has_audio,
        sharded: false,
        kv_k_per_token: header.kv_k_per_token,
        kv_v_per_token: header.kv_v_per_token,
        layer_count: header.block_count,
        is_moe: header.expert_count > 0,
    })
}

/// Scan one or more directories recursively for GGUF models. Sharded models are grouped and
/// exposed through their first shard with summed size and parameter count.
pub fn scan_models(dirs: &[PathBuf]) -> Vec<ModelInfo> {
    let mut files: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        collect_gguf(dir, 8, &mut files);
    }
    files.sort();
    files.dedup();

    // Group shards by directory + prefix, keep everything else as a standalone model.
    let mut shards: BTreeMap<String, Vec<(PathBuf, u32, u32)>> = BTreeMap::new();
    let mut singles: Vec<PathBuf> = Vec::new();
    for path in files {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some((prefix, idx, total)) = shard_parts(&stem) {
            let dir = path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let key = format!("{dir}|{}|{total}", prefix.to_lowercase());
            shards.entry(key).or_default().push((path, idx, total));
        } else {
            singles.push(path);
        }
    }

    let mut models = Vec::new();
    for path in singles {
        if let Some(m) = build_model(&path, None) {
            models.push(m);
        }
    }
    for (_, mut group) in shards {
        group.sort_by_key(|(_, idx, _)| *idx);
        let Some((first, _, _)) = group.first() else {
            continue;
        };
        if first
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_mmproj_name)
        {
            continue;
        }
        let Some(mut model) = build_model(first, None) else {
            continue;
        };
        let mut total_size = 0u64;
        let mut total_params = 0u64;
        let mut ctx = model.ctx_len;
        for (p, _, _) in &group {
            total_size =
                total_size.saturating_add(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
            if let Ok(h) = read_header(p) {
                total_params = total_params.saturating_add(h.params);
                ctx = ctx.max(h.ctx_len);
            }
        }
        model.size_bytes = total_size;
        model.params = total_params;
        model.ctx_len = ctx;
        model.sharded = true;
        models.push(model);
    }
    models.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.quant.cmp(&b.quant))
    });
    models
}

/// Inspect a GGUF file picked manually, folding in sibling shards so its reported size
/// matches what llama.cpp will actually load.
pub fn inspect_model(path: &Path) -> Option<ModelInfo> {
    let path = first_shard_path(path);
    let mut model = build_model(&path, None)?;
    let files = model_files(&path);
    if files.len() > 1 {
        let mut total_size = 0u64;
        let mut total_params = 0u64;
        for p in &files {
            total_size =
                total_size.saturating_add(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0));
            if let Ok(h) = read_header(p) {
                total_params = total_params.saturating_add(h.params);
                model.ctx_len = model.ctx_len.max(h.ctx_len);
            }
        }
        model.size_bytes = total_size;
        model.params = total_params;
        model.sharded = true;
    }
    Some(model)
}

/// All files belonging to a model: the GGUF itself plus sibling shards when it is a shard.
pub fn model_files(path: &Path) -> Vec<PathBuf> {
    let mut files = vec![path.to_path_buf()];
    let Some(parent) = path.parent() else {
        return files;
    };
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return files;
    };
    let Some((prefix, _, total)) = shard_parts(stem) else {
        return files;
    };
    if let Ok(entries) = std::fs::read_dir(parent) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(s) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if let Some((other_prefix, _, other_total)) = shard_parts(s)
                && other_total == total
                && other_prefix.eq_ignore_ascii_case(&prefix)
                && !files.iter().any(|existing| existing == &p)
            {
                files.push(p);
            }
        }
    }
    files
}

/// Delete a model from disk, including all shards. Returns the number of removed files and
/// their total size in bytes.
pub fn delete_model_files(path: &Path) -> Result<(usize, u64), String> {
    let mut removed = 0usize;
    let mut bytes = 0u64;
    let mut errors = Vec::new();
    for file in model_files(path) {
        let size = match std::fs::metadata(&file) {
            Ok(meta) => meta.len(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                errors.push(format!("{}: {err}", file.display()));
                continue;
            }
        };
        match std::fs::remove_file(&file) {
            Ok(()) => {
                removed += 1;
                bytes = bytes.saturating_add(size);
            }
            Err(err) => errors.push(format!("{}: {err}", file.display())),
        }
    }
    if errors.is_empty() {
        Ok((removed, bytes))
    } else {
        Err(errors.join("; "))
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} ГБ", b / GIB)
    } else if b >= MIB {
        format!("{:.1} МБ", b / MIB)
    } else if b >= KIB {
        format!("{:.0} КБ", b / KIB)
    } else {
        format!("{bytes} Б")
    }
}

pub fn format_params(params: u64) -> String {
    if params == 0 {
        return "—".into();
    }
    let p = params as f64;
    if p >= 1e12 {
        format!("{:.2}T", p / 1e12)
    } else if p >= 1e11 {
        format!("{:.0}B", p / 1e9)
    } else if p >= 1e9 {
        let v = p / 1e9;
        if (v - v.round()).abs() < 0.05 {
            format!("{v:.0}B")
        } else {
            format!("{v:.1}B")
        }
    } else if p >= 1e6 {
        format!("{:.0}M", p / 1e6)
    } else {
        format!("{params}")
    }
}

pub fn format_ctx(ctx: u64) -> String {
    if ctx == 0 {
        "—".into()
    } else if ctx % 1024 == 0 {
        format!("{}K", ctx / 1024)
    } else if ctx >= 1024 {
        format!("{:.1}K", ctx as f64 / 1024.0)
    } else {
        format!("{ctx}")
    }
}

pub fn format_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.0}K", n as f64 / 1_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        format!("{n}")
    }
}

pub fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "—".into();
    }
    format!("{}/с", format_bytes(bytes_per_sec as u64))
}

pub fn format_duration(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h} ч {m:02} мин")
    } else if m > 0 {
        format!("{m} мин {s:02} с")
    } else {
        format!("{s} с")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quant_detection() {
        assert_eq!(
            quant_from_filename("Qwen3-8B-Q4_K_M.gguf").as_deref(),
            Some("Q4_K_M")
        );
        assert_eq!(
            quant_from_filename("model-IQ4_XS.gguf").as_deref(),
            Some("IQ4_XS")
        );
        assert_eq!(
            quant_from_filename("deepseek-BF16.gguf").as_deref(),
            Some("BF16")
        );
        assert_eq!(
            quant_from_filename("model-q8_0.gguf").as_deref(),
            Some("Q8_0")
        );
        assert_eq!(quant_from_filename("whatever.gguf"), None);
    }

    #[test]
    fn shard_parsing() {
        assert_eq!(
            shard_parts("Qwen-00001-of-00004"),
            Some(("Qwen".into(), 1, 4))
        );
        assert_eq!(
            shard_parts("Qwen-00004-of-00004"),
            Some(("Qwen".into(), 4, 4))
        );
        assert_eq!(shard_parts("Qwen-Q4_K_M"), None);
    }

    #[test]
    fn sharded_model_files_are_deleted_together() {
        let dir = std::env::temp_dir().join(format!(
            "ik_llama_ui_shards_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("Model-Q4_K_M-00001-of-00002.gguf");
        let second = dir.join("Model-Q4_K_M-00002-of-00002.gguf");
        let other = dir.join("Other-Q4_K_M-00001-of-00002.gguf");
        std::fs::write(&first, b"a").unwrap();
        std::fs::write(&second, b"bb").unwrap();
        std::fs::write(&other, b"c").unwrap();

        let files = model_files(&first);
        assert_eq!(files.len(), 2);
        assert!(files.contains(&first) && files.contains(&second));
        let (removed, bytes) = delete_model_files(&first).unwrap();
        assert_eq!(removed, 2);
        assert_eq!(bytes, 3);
        assert!(!first.exists());
        assert!(!second.exists());
        assert!(other.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shard_path_resolves_to_first_shard() {
        let dir = std::env::temp_dir().join(format!(
            "ik_llama_ui_first_shard_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("Model-Q4_K_M-00001-of-00002.gguf");
        let second = dir.join("Model-Q4_K_M-00002-of-00002.gguf");
        let single = dir.join("Model-Q4_K_M.gguf");
        for p in [&first, &second, &single] {
            std::fs::write(p, b"x").unwrap();
        }
        assert_eq!(first_shard_path(&first), first);
        assert_eq!(first_shard_path(&second), first);
        assert_eq!(first_shard_path(&single), single);

        std::fs::remove_file(&first).unwrap();
        assert_eq!(first_shard_path(&second), second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formatters() {
        assert_eq!(format_ctx(131072), "128K");
        assert_eq!(format_ctx(40960), "40K");
        assert_eq!(format_params(8_030_000_000), "8B");
        assert_eq!(format_params(671_000_000_000), "671B");
        assert_eq!(format_bytes(5 * 1024 * 1024 * 1024), "5.00 ГБ");
        assert_eq!(format_duration(65.0), "1 мин 05 с");
        assert_eq!(format_count(34_959_868), "35.0M");
    }

    #[test]
    fn reads_hybrid_kv_metadata() {
        let dir = std::env::temp_dir().join(format!(
            "ik_llama_ui_kv_meta_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("Hybrid-Q4_0.gguf");
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(&0x4655_4747u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&0u64.to_le_bytes()); // tensor count
        b.extend_from_slice(&10u64.to_le_bytes()); // kv count
        let push_str = |b: &mut Vec<u8>, s: &str| {
            b.extend_from_slice(&(s.len() as u64).to_le_bytes());
            b.extend_from_slice(s.as_bytes());
        };
        let push_u32 = |b: &mut Vec<u8>, key: &str, v: u32| {
            push_str(b, key);
            b.extend_from_slice(&4u32.to_le_bytes());
            b.extend_from_slice(&v.to_le_bytes());
        };
        push_str(&mut b, "general.architecture");
        b.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut b, "qwen35");
        push_u32(&mut b, "qwen35.context_length", 262144);
        push_u32(&mut b, "qwen35.block_count", 65);
        push_u32(&mut b, "qwen35.embedding_length", 5120);
        push_u32(&mut b, "qwen35.attention.head_count", 24);
        push_u32(&mut b, "qwen35.attention.head_count_kv", 4);
        push_u32(&mut b, "qwen35.attention.key_length", 256);
        push_u32(&mut b, "qwen35.attention.value_length", 256);
        push_u32(&mut b, "qwen35.full_attention_interval", 4);
        push_u32(&mut b, "qwen35.expert_count", 8);
        std::fs::write(&path, &b).unwrap();

        let info = inspect_model(&path).unwrap();
        // 65 blocks / 4 = 16 full-attention layers, 4 KV heads, 256-dim K/V.
        assert_eq!(info.layer_count, 65);
        assert_eq!(info.kv_k_per_token, 16 * 4 * 256);
        assert_eq!(info.kv_v_per_token, 16 * 4 * 256);
        assert!(info.is_moe);
        // The same metadata can be parsed from a remote header prefix without tensor data.
        let meta = parse_kv_meta_prefix(&b).unwrap();
        assert_eq!(meta.ctx_len, 262144);
        assert_eq!(meta.kv_k_per_token, 16 * 4 * 256);
        assert_eq!(meta.layer_count, 65);
        assert_eq!(parse_kv_meta_prefix(&b[..12]), None);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn synthetic_gguf_roundtrip() {
        // Build a minimal valid GGUF v3 file in a temp path and parse it.
        let dir = std::env::temp_dir().join("ik_llama_ui_test_gguf");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("Tiny-Q4_K_M.gguf");
        let mut b: Vec<u8> = Vec::new();
        b.extend_from_slice(&0x4655_4747u32.to_le_bytes());
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&1u64.to_le_bytes()); // tensor count
        b.extend_from_slice(&3u64.to_le_bytes()); // kv count
        let push_str = |b: &mut Vec<u8>, s: &str| {
            b.extend_from_slice(&(s.len() as u64).to_le_bytes());
            b.extend_from_slice(s.as_bytes());
        };
        // general.architecture = "qwen3"
        push_str(&mut b, "general.architecture");
        b.extend_from_slice(&8u32.to_le_bytes());
        push_str(&mut b, "qwen3");
        // qwen3.context_length = 40960
        push_str(&mut b, "qwen3.context_length");
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&40960u32.to_le_bytes());
        // general.file_type = 15 (Q4_K_M)
        push_str(&mut b, "general.file_type");
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&15u32.to_le_bytes());
        // tensor: "blk.0.weight" dims [4, 8] type 0 offset 0
        push_str(&mut b, "blk.0.weight");
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&4u64.to_le_bytes());
        b.extend_from_slice(&8u64.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&0u64.to_le_bytes());
        std::fs::write(&path, &b).unwrap();
        let info = inspect_model(&path).unwrap();
        assert_eq!(info.arch, "qwen3");
        assert_eq!(info.ctx_len, 40960);
        assert_eq!(info.params, 32);
        assert_eq!(info.quant, "Q4_K_M");
        let _ = std::fs::remove_file(&path);
    }
}
