//! Lightweight detection of the current PC's memory (RAM and NVIDIA VRAM).
//!
//! Used by the Models page to filter GGUF models that fit into this machine's memory.

use crate::engine_dist::run_quick;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PcSpecs {
    pub ram_bytes: Option<u64>,
    pub vram_bytes: Option<u64>,
}

impl PcSpecs {
    pub fn known(&self) -> bool {
        self.ram_bytes.is_some() || self.vram_bytes.is_some()
    }

    pub fn total_memory(&self) -> Option<u64> {
        if !self.known() {
            return None;
        }
        Some(
            self.ram_bytes
                .unwrap_or(0)
                .saturating_add(self.vram_bytes.unwrap_or(0)),
        )
    }

    /// Memory budget for model weights + KV cache: 80% of RAM + VRAM, leaving headroom for
    /// the OS, compute buffers and other running applications.
    pub fn model_budget(&self) -> Option<u64> {
        self.total_memory()
            .map(|total| (total as f64 * 0.8) as u64)
    }

    pub fn fits(&self, bytes: u64) -> bool {
        bytes > 0 && self.model_budget().is_some_and(|budget| bytes <= budget)
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(ram) = self.ram_bytes {
            parts.push(format!("RAM {}", format_memory(ram)));
        }
        if let Some(vram) = self.vram_bytes {
            parts.push(format!("VRAM {}", format_memory(vram)));
        }
        parts.join(" · ")
    }
}

pub fn format_memory(bytes: u64) -> String {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let gib = bytes as f64 / GIB;
    if gib >= 1.0 {
        if (gib - gib.round()).abs() < 0.05 {
            format!("{gib:.0} ГБ")
        } else {
            format!("{gib:.1} ГБ")
        }
    } else {
        format!("{:.0} МБ", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn detect_ram_bytes() -> Option<u64> {
    if cfg!(target_os = "windows") {
        let script = "[int64](Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory";
        if let Some(text) = run_quick(
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", script],
        ) && let Ok(bytes) = text.trim().parse::<u64>()
            && bytes > 0
        {
            return Some(bytes);
        }
        if let Some(text) = run_quick(
            "wmic",
            &["OS", "get", "TotalVisibleMemorySize", "/value"],
        ) {
            for line in text.lines() {
                if let Some(value) = line.trim().strip_prefix("TotalVisibleMemorySize=")
                    && let Ok(kb) = value.trim().parse::<u64>()
                    && kb > 0
                {
                    return Some(kb.saturating_mul(1024));
                }
            }
        }
        None
    } else if cfg!(target_os = "linux") {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
                return (kb > 0).then_some(kb.saturating_mul(1024));
            }
        }
        None
    } else if cfg!(target_os = "macos") {
        run_quick("sysctl", &["-n", "hw.memsize"])
            .and_then(|text| text.trim().parse::<u64>().ok())
            .filter(|bytes| *bytes > 0)
    } else {
        None
    }
}

fn detect_vram_bytes() -> Option<u64> {
    let text = run_quick(
        "nvidia-smi",
        &[
            "--query-gpu=memory.total",
            "--format=csv,noheader,nounits",
        ],
    )?;
    let mut total_mib: u64 = 0;
    for line in text.lines() {
        if let Ok(mib) = line.trim().parse::<u64>() {
            total_mib = total_mib.saturating_add(mib);
        }
    }
    (total_mib > 0).then_some(total_mib.saturating_mul(1024 * 1024))
}

pub fn detect_pc_specs() -> PcSpecs {
    PcSpecs {
        ram_bytes: detect_ram_bytes(),
        vram_bytes: detect_vram_bytes(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn budget_combines_ram_and_vram_with_headroom() {
        let specs = PcSpecs {
            ram_bytes: Some(32 * GIB),
            vram_bytes: Some(4 * GIB),
        };
        assert_eq!(specs.total_memory(), Some(36 * GIB));
        assert_eq!(specs.model_budget(), Some((36.0 * 0.8 * GIB as f64) as u64));
        assert!(specs.fits(28 * GIB));
        assert!(!specs.fits(30 * GIB));
        assert!(!specs.fits(0));
    }

    #[test]
    fn unknown_specs_fit_nothing() {
        let specs = PcSpecs::default();
        assert!(!specs.known());
        assert_eq!(specs.model_budget(), None);
        assert!(!specs.fits(1024));
    }

    #[test]
    fn summary_formats_known_memory() {
        let specs = PcSpecs {
            ram_bytes: Some(32 * GIB),
            vram_bytes: Some(4 * GIB),
        };
        assert_eq!(specs.summary(), "RAM 32 ГБ · VRAM 4 ГБ");
    }
}
