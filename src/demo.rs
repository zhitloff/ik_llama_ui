//! Deterministic demo data for headless snapshots (\`--scene ...\`) and UI review.
//! Nothing here touches the network, the disk or running processes.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use rune::TextEdit;

use crate::config::{Preset, ThemeMode};
use crate::engine::{EngineCheck, ServerMetrics, ServerProps};
use crate::engine_dist::{EngineAsset, EngineRelease, HardwareInfo};
use crate::gguf::ModelInfo;
use crate::hf::{HfFile, HfModel};
use crate::params::Category;
use crate::pc::PcSpecs;
use crate::state::{
    AppState, DownloadStatus, DownloadView, LogEntry, ModelsTab, Page, ServerPhase, ServerView,
};

fn model(
    name: &str,
    file: &str,
    arch: &str,
    quant: &str,
    gib: f64,
    params: u64,
    ctx: u64,
    vision: bool,
) -> ModelInfo {
    ModelInfo {
        path: format!("C:\\models\\demo\\{file}"),
        name: name.to_string(),
        arch: arch.to_string(),
        quant: quant.to_string(),
        size_bytes: (gib * 1024.0 * 1024.0 * 1024.0) as u64,
        params,
        ctx_len: ctx,
        has_vision: vision,
        sharded: false,
        kv_k_per_token: 0,
        kv_v_per_token: 0,
        layer_count: 0,
        is_moe: name.to_lowercase().contains("a3b") || name.to_lowercase().contains("a22b"),
    }
}

fn hf(id: &str, downloads: u64, likes: u64, pipeline: &str, tags: &[&str], gated: bool) -> HfModel {
    HfModel {
        id: id.to_string(),
        downloads,
        likes,
        pipeline_tag: Some(pipeline.to_string()),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        gated: if gated {
            serde_json::Value::String("manual".into())
        } else {
            serde_json::Value::Bool(false)
        },
    }
}

fn file(filename: &str, size_gb: f64, quant: &str, is_mmproj: bool) -> HfFile {
    HfFile {
        filename: filename.to_string(),
        size: (size_gb * 1_000_000_000.0) as u64,
        quant: quant.to_string(),
        is_mmproj,
    }
}

fn log(line: &str) -> LogEntry {
    LogEntry {
        run_id: 1,
        line: line.to_string(),
    }
}

pub fn seed_demo(s: &mut AppState) {
    s.demo_mode = true;
    s.config.theme = ThemeMode::Dark;
    s.config.engine_path = "C:\\ik_llama.cpp\\build\\bin\\llama-server.exe".into();
    s.config.models_dir = "C:\\models".into();
    let models = vec![
        model(
            "Qwen3-8B",
            "unsloth\\Qwen3-8B-GGUF\\Qwen3-8B-Q4_K_M.gguf",
            "qwen3",
            "Q4_K_M",
            4.58,
            8_030_000_000,
            40_960,
            false,
        ),
        model(
            "Qwen3-30B-A3B",
            "unsloth\\Qwen3-30B-A3B-GGUF\\Qwen3-30B-A3B-Q4_K_M.gguf",
            "qwen3moe",
            "Q4_K_M",
            17.3,
            30_500_000_000,
            262_144,
            false,
        ),
        model(
            "DeepSeek-R1-Distill-Qwen-14B",
            "unsloth\\DeepSeek-R1-Distill-Qwen-14B-GGUF\\DeepSeek-R1-Distill-Qwen-14B-Q5_K_M.gguf",
            "qwen2",
            "Q5_K_M",
            10.5,
            14_800_000_000,
            131_072,
            false,
        ),
        model(
            "Llama-3.3-70B-Instruct",
            "bartowski\\Llama-3.3-70B-Instruct-GGUF\\Llama-3.3-70B-Instruct-Q4_K_M.gguf",
            "llama",
            "Q4_K_M",
            39.6,
            70_600_000_000,
            131_072,
            false,
        ),
        model(
            "gemma-3-27b-it",
            "unsloth\\gemma-3-27b-it-GGUF\\gemma-3-27b-it-Q6_K.gguf",
            "gemma3",
            "Q6_K",
            22.1,
            27_200_000_000,
            131_072,
            true,
        ),
    ];
    s.config.selected_model = models[0].path.clone();
    s.models = models;

    s.config.overrides.clear();
    for (k, v) in [
        ("ctx-size", "32768"),
        ("gpu-layers", "99"),
        ("threads", "12"),
        ("cache-type-k", "q8_0"),
        ("cache-type-v", "q8_0"),
        ("temp", "0.7"),
        ("jinja", "true"),
        ("metrics", "true"),
        ("parallel", "2"),
        ("repeat-penalty", "1.05"),
    ] {
        s.config.overrides.insert(k.to_string(), v.to_string());
    }
    s.config.presets = vec![
        Preset {
            name: "Быстрый чат".into(),
            overrides: [
                ("ctx-size".to_string(), "8192".to_string()),
                ("temp".to_string(), "0.6".to_string()),
            ]
            .into_iter()
            .collect(),
        },
        Preset {
            name: "Длинный контекст".into(),
            overrides: [
                ("ctx-size".to_string(), "131072".to_string()),
                ("cache-type-k".to_string(), "q8_0".to_string()),
                ("cache-type-v".to_string(), "q8_0".to_string()),
                ("flash-attn".to_string(), "on".to_string()),
            ]
            .into_iter()
            .collect(),
        },
        Preset {
            name: "MoE на CPU".into(),
            overrides: [
                ("cpu-moe".to_string(), "true".to_string()),
                ("ctx-size".to_string(), "16384".to_string()),
                ("threads".to_string(), "16".to_string()),
            ]
            .into_iter()
            .collect(),
        },
    ];

    s.engine_checked = EngineCheck {
        path: s.config.engine_path.clone(),
        exists: true,
        version: Some("version: 5136 (ik_llama.cpp, build b5136)".into()),
        detail: None,
    };
    s.engine_checking = false;

    s.server = ServerView {
        phase: ServerPhase::Running,
        run_id: 1,
        pid: Some(48_212),
        started_at: Some(Instant::now() - Duration::from_secs(7_245)),
        base_url: "http://127.0.0.1:8080".into(),
        error: None,
        note: None,
        health_text: "ok".into(),
        props: Some(ServerProps {
            model_alias: Some("qwen3-8b".into()),
            model_path: Some(s.config.selected_model.clone()),
            total_slots: Some(2),
            ctx_size: Some(32768),
        }),
        metrics: Some(ServerMetrics {
            prompt_tokens_total: 182_340,
            tokens_predicted_total: 95_812,
            prompt_tokens_per_sec: 812.4,
            predicted_tokens_per_sec: 38.6,
            kv_cache_usage: 0.42,
            requests_processing: 0,
            requests_deferred: 0,
        }),
        metrics_seen: true,
        latency_ms: Some(2),
    };

    let mut logs = VecDeque::new();
    for line in [
        "0.00.118.402 I srv  llama_server: loading model",
        "0.00.119.015 I srv  llama_server: model loaded: C:\\models\\demo\\unsloth\\Qwen3-8B-GGUF\\Qwen3-8B-Q4_K_M.gguf",
        "0.00.119.204 I srv  llama_server: build: 5136 (ik_llama.cpp), backend: CUDA",
        "0.00.119.205 I srv  llama_server: system info: 24 CPU cores, 64.0 GiB RAM",
        "0.00.119.206 I srv  llama_server: device 0: NVIDIA GeForce RTX 4090, 24564 MiB",
        "0.00.119.436 I srv  llama_server: offloading 36 repeating layers to GPU",
        "0.00.421.882 I srv  llama_server: model loaded, context size = 32768, kv cache K/V = q8_0/q8_0",
        "0.00.422.104 I srv  llama_server: flash attention enabled, graph reuse enabled",
        "0.00.423.210 I srv  llama_server: warming up the model with an empty run",
        "1.84.512.033 I srv  llama_server: model warmed up, starting HTTP server",
        "1.84.513.001 I srv  llama_server: server is listening on http://127.0.0.1:8080",
        "1.84.513.018 I srv  llama_server: using 2 threads for HTTP, 2 slots",
        "1845.20.004 I srv  update_slots: all slots are idle",
        "2012.44.771 I srv  log_server_r: request: POST /v1/chat/completions 127.0.0.1 200",
        "2013.92.410 I srv  update_slots: decoding, prompt 214 tokens, generated 386 tokens, 38.6 t/s",
        "2014.01.028 I srv  log_server_r: request: POST /v1/chat/completions 127.0.0.1 200",
    ] {
        logs.push_back(log(line));
    }
    s.logs = logs;
    s.log_follow = true;

    s.search_query = "Qwen3 GGUF".into();
    s.inputs.hf_query = TextEdit::new("Qwen3 GGUF");
    s.search_results = vec![
        hf(
            "unsloth/Qwen3-8B-GGUF",
            9_407_256,
            6_243,
            "text-generation",
            &["gguf", "qwen3", "imatrix", "conversational"],
            false,
        ),
        hf(
            "unsloth/Qwen3-30B-A3B-GGUF",
            5_115_840,
            3_910,
            "text-generation",
            &["gguf", "qwen3", "moe", "imatrix"],
            false,
        ),
        hf(
            "unsloth/Qwen3.8-Flash-Next-GGUF",
            8_830_631,
            1_897,
            "image-text-to-text",
            &["gguf", "qwen", "vision", "reasoning"],
            false,
        ),
        hf(
            "bartowski/DeepSeek-R1-Distill-Qwen-14B-GGUF",
            1_284_302,
            2_118,
            "text-generation",
            &["gguf", "reasoning", "imatrix"],
            false,
        ),
        hf(
            "unsloth/gemma-3-27b-it-GGUF",
            2_736_115,
            1_442,
            "image-text-to-text",
            &["gguf", "vision", "imatrix"],
            true,
        ),
        hf(
            "ISTA-DASLab/Qwen3-8B-GSQ-RCO-GGUF",
            84_562,
            127,
            "text-generation",
            &["gguf", "arxiv", "quantization"],
            false,
        ),
    ];
    const GIB: u64 = 1024 * 1024 * 1024;
    s.pc_specs = PcSpecs {
        ram_bytes: Some(32 * GIB),
        vram_bytes: Some(4 * GIB),
    };
    s.pc_specs_detecting = false;
    s.fit_only = false;
    s.moe_only = false;
    s.search_sizes.clear();
    s.search_sizes_inflight.clear();
    for (repo, gib) in [
        ("unsloth/Qwen3-8B-GGUF", 4.98_f64),
        ("unsloth/Qwen3-30B-A3B-GGUF", 17.3),
        ("unsloth/Qwen3.8-Flash-Next-GGUF", 12.4),
        ("bartowski/DeepSeek-R1-Distill-Qwen-14B-GGUF", 10.5),
        ("unsloth/gemma-3-27b-it-GGUF", 22.1),
        ("ISTA-DASLab/Qwen3-8B-GSQ-RCO-GGUF", 4.6),
    ] {
        s.search_sizes.insert(
            repo.to_string(),
            Some(crate::hf::RepoFit {
                size_bytes: (gib * GIB as f64) as u64,
                kv: None,
            }),
        );
    }
    s.selected_repo = Some("unsloth/Qwen3-8B-GGUF".into());
    s.files_repo = "unsloth/Qwen3-8B-GGUF".into();
    s.files = vec![
        file("Qwen3-8B-Q2_K.gguf", 3.28, "Q2_K", false),
        file("Qwen3-8B-Q3_K_M.gguf", 4.12, "Q3_K_M", false),
        file("Qwen3-8B-Q4_K_M.gguf", 4.98, "Q4_K_M", false),
        file("Qwen3-8B-Q5_K_M.gguf", 5.75, "Q5_K_M", false),
        file("Qwen3-8B-Q6_K.gguf", 6.56, "Q6_K", false),
        file("Qwen3-8B-Q8_0.gguf", 8.51, "Q8_0", false),
        file("Qwen3-8B-BF16.gguf", 16.39, "BF16", false),
    ];
    s.files_loading = false;
    s.files_error = None;
    s.search_error = None;
    s.searching = false;

    s.downloads = vec![DownloadView {
        id: AppState::download_id("unsloth/Qwen3-30B-A3B-GGUF", "Qwen3-30B-A3B-Q4_K_M.gguf"),
        repo: "unsloth/Qwen3-30B-A3B-GGUF".into(),
        filename: "Qwen3-30B-A3B-Q4_K_M.gguf".into(),
        quant: "Q4_K_M".into(),
        total: 18_600_000_000,
        downloaded: 7_850_000_000,
        speed_bps: 23_700_000.0,
        status: DownloadStatus::Running,
        cancel: Arc::new(AtomicBool::new(false)),
    }];

    s.inputs.engine_path = TextEdit::new(&s.config.engine_path);
    s.inputs.models_dir = TextEdit::new(&s.config.models_dir);
    s.inputs.hf_token = TextEdit::default();
    s.inputs.model_filter = TextEdit::default();
    s.inputs.files_filter = TextEdit::default();
    s.inputs.param_filter = TextEdit::default();
    s.inputs.preset_name = TextEdit::default();
    s.notice = None;
    s.param_errors.clear();
    s.sync_param_inputs();
    s.page = Page::Overview;
    s.models_tab = ModelsTab::Installed;
    s.param_category = Category::Context;
    s.presets_open = false;
}

fn seeded(s: &mut AppState) {
    seed_demo(s);
}

pub fn scene_overview(s: &mut AppState) {
    seeded(s);
    s.page = Page::Overview;
}

pub fn scene_server(s: &mut AppState) {
    seeded(s);
    s.page = Page::Server;
}

pub fn scene_models(s: &mut AppState) {
    seeded(s);
    s.page = Page::Models;
    s.models_tab = ModelsTab::Installed;
}

pub fn scene_search(s: &mut AppState) {
    seeded(s);
    s.page = Page::Models;
    s.models_tab = ModelsTab::Search;
}

pub fn scene_params(s: &mut AppState) {
    seeded(s);
    s.page = Page::Params;
    s.param_category = Category::Context;
    s.presets_open = true;
}

pub fn scene_params_ik(s: &mut AppState) {
    seeded(s);
    s.page = Page::Params;
    s.param_category = Category::Ik;
}

pub fn scene_params_sampling(s: &mut AppState) {
    seeded(s);
    s.page = Page::Params;
    s.param_category = Category::Sampling;
}

pub fn scene_logs(s: &mut AppState) {
    seeded(s);
    s.page = Page::Logs;
}

fn seed_engine_release(s: &mut AppState) {
    let tag = "main-b5849-7718388";
    let base = format!("https://github.com/Thireus/ik_llama.cpp/releases/download/{tag}");
    let asset = |suffix: &str,
                 label: &str,
                 backend: &str,
                 instr: &str,
                 size: u64,
                 runtime: u64,
                 recommended: bool| {
        let name = format!("ik_llama-{tag}-bin-win-{suffix}.zip");
        let runtime_name = if runtime > 0 {
            Some(name.replacen("ik_llama-", "ik_llama-cudart-", 1))
        } else {
            None
        };
        EngineAsset {
            url: format!("{base}/{name}"),
            name,
            size,
            runtime_url: runtime_name.as_ref().map(|n| format!("{base}/{n}")),
            runtime_name,
            runtime_size: runtime,
            label: label.to_string(),
            backend: backend.to_string(),
            instr: instr.to_string(),
            recommended,
        }
    };
    let assets = vec![
        asset(
            "cuda-12.8-x64-avx2",
            "CUDA 12.8 · AVX2",
            "cuda",
            "avx2",
            1_342_700_000,
            537_300_000,
            true,
        ),
        asset(
            "cuda-12.8-x64-avx512",
            "CUDA 12.8 · AVX-512",
            "cuda",
            "avx512",
            1_342_400_000,
            537_300_000,
            false,
        ),
        asset(
            "cpu-x64-avx512",
            "CPU · AVX-512",
            "cpu",
            "avx512",
            32_300_000,
            0,
            false,
        ),
        asset(
            "cpu-x64-avx2",
            "CPU · AVX2",
            "cpu",
            "avx2",
            32_500_000,
            0,
            false,
        ),
    ];
    s.engine_selected_asset = Some(assets[0].name.clone());
    s.engine_release = Some(EngineRelease {
        tag: tag.to_string(),
        published_at: Some("2026-12-08T09:28:22Z".into()),
        html_url: format!("https://github.com/Thireus/ik_llama.cpp/releases/tag/{tag}"),
        assets,
        hardware: HardwareInfo {
            os: "windows".into(),
            arch: "x86_64".into(),
            avx512: false,
            avx2: true,
            gpu: Some("NVIDIA GeForce RTX 3050 Laptop GPU".into()),
            cuda_driver: Some("13.2".into()),
        },
    });
    s.engine_release_checking = false;
    s.engine_release_error = None;
}

pub fn scene_settings(s: &mut AppState) {
    seeded(s);
    seed_engine_release(s);
    s.page = Page::Settings;
}

pub fn scene_stopped(s: &mut AppState) {
    seeded(s);
    s.demo_mode = true;
    s.page = Page::Overview;
    let (host, port) = crate::params::server_bind(&s.config.overrides);
    s.server = ServerView {
        base_url: crate::engine::base_url(&host, port),
        ..ServerView::default()
    };
    s.logs.clear();
    s.downloads.clear();
    s.models.clear();
    s.config.selected_model.clear();
    s.config.overrides.clear();
    s.sync_param_inputs();
}

pub fn scene_search_light(s: &mut AppState) {
    scene_search(s);
    s.config.theme = ThemeMode::Light;
}

pub fn scene_overview_light(s: &mut AppState) {
    scene_overview(s);
    s.config.theme = ThemeMode::Light;
}

pub fn scene_params_light(s: &mut AppState) {
    scene_models(s);
    s.config.theme = ThemeMode::Light;
    s.page = Page::Params;
    s.param_category = Category::Gpu;
    s.presets_open = false;
}

pub fn scene_overview_vscode(s: &mut AppState) {
    scene_overview(s);
    s.config.theme = ThemeMode::VsCode;
}

pub fn scene_settings_vscode(s: &mut AppState) {
    scene_settings(s);
    s.config.theme = ThemeMode::VsCode;
}

pub static SCENES: &[(&str, fn(&mut AppState))] = &[
    ("overview", scene_overview),
    ("server", scene_server),
    ("models", scene_models),
    ("search", scene_search),
    ("params", scene_params),
    ("params-ik", scene_params_ik),
    ("params-sampling", scene_params_sampling),
    ("logs", scene_logs),
    ("settings", scene_settings),
    ("stopped", scene_stopped),
    ("search-light", scene_search_light),
    ("overview-light", scene_overview_light),
    ("params-light", scene_params_light),
    ("overview-vscode", scene_overview_vscode),
    ("settings-vscode", scene_settings_vscode),
];
