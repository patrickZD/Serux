//! Load of this computer for the status bar (T153, DESIGN.md 3.1.15).
//!
//! The numbers are for the status bar only. No AI tool, `<serux_context>`, audit
//! record, log line or conversation record reads or carries them, so this module
//! is not a `host_probe` topic (RL-18 limits the AI's reading of the host, and
//! this is not that path). The reading sits behind `HostSampler` so tests use a
//! fake and CI needs no hardware.

use std::sync::{Arc, Mutex};

use serde::Serialize;
use sysinfo::System;

/// One reading. A field is `None` when that load cannot be read; the window hides
/// the item then and never shows a made-up 0.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostSample {
    pub cpu_percent: Option<u8>,
    pub memory_percent: Option<u8>,
    pub gpu_percent: Option<u8>,
}

impl HostSample {
    /// A sampler may report more than 100 (a counter glitch); the bar never does.
    fn clamped(self) -> Self {
        let cap = |v: Option<u8>| v.map(|p| p.min(100));
        Self {
            cpu_percent: cap(self.cpu_percent),
            memory_percent: cap(self.memory_percent),
            gpu_percent: cap(self.gpu_percent),
        }
    }
}

/// Reads the load of this computer. `sample` may block for a short while, so the
/// command calls it off the async runtime.
pub trait HostSampler: Send + Sync {
    fn sample(&self) -> HostSample;
}

/// Placeholder that reports nothing — used only in tests or when sysinfo cannot
/// be initialised.
#[derive(Debug, Default)]
pub struct UnavailableSampler;

impl HostSampler for UnavailableSampler {
    fn sample(&self) -> HostSample {
        HostSample::default()
    }
}

/// Reads CPU and memory from `sysinfo::System`. GPU is not covered by sysinfo
/// so it stays `None` for now (the window hides the item). The `System` is kept
/// across polls so the second and later readings return a useful CPU average.
pub struct SysInfoSampler {
    sys: Mutex<System>,
}

impl SysInfoSampler {
    pub fn new() -> Option<Self> {
        let mut sys = System::new().ok()?;
        // First refresh seeds the counters; the value is meaningless.
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        Some(Self {
            sys: Mutex::new(sys),
        })
    }
}

impl HostSampler for SysInfoSampler {
    fn sample(&self) -> HostSample {
        let Ok(mut sys) = self.sys.lock() else {
            return HostSample::default();
        };
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let cpu = sys.global_cpu_usage();
        let total_mem = sys.total_memory();
        let used_mem = sys.used_memory();
        let mem_pct = if total_mem > 0 {
            Some(((used_mem as f64 / total_mem as f64) * 100.0).round() as u8)
        } else {
            None
        };
        HostSample {
            cpu_percent: Some(cpu.round() as u8),
            memory_percent: mem_pct,
            gpu_percent: None,
        }
    }
}

/// The sampler the window polls, held as Tauri state.
#[derive(Clone)]
pub struct HostSamplerState(pub Arc<dyn HostSampler>);

impl Default for HostSamplerState {
    fn default() -> Self {
        match SysInfoSampler::new() {
            Some(s) => Self(Arc::new(s)),
            None => Self(Arc::new(UnavailableSampler)),
        }
    }
}

/// One reading, with every value held to 0..=100.
fn read(sampler: &dyn HostSampler) -> HostSample {
    sampler.sample().clamped()
}

/// One reading for the status bar. It cannot fail: a sampler that cannot read
/// returns `None` fields, and a panicking one yields an empty reading, so the
/// terminal and the rest of the bar are untouched (RL-06).
// Tauri requires async commands with borrowed State arguments to return a Result; this one
// never fails (see the doc comment above).
#[allow(clippy::result_unit_err)]
#[tauri::command]
pub async fn host_sample(state: tauri::State<'_, HostSamplerState>) -> Result<HostSample, ()> {
    let sampler = Arc::clone(&state.0);
    let joined = tauri::async_runtime::spawn_blocking(move || read(sampler.as_ref())).await;
    Ok(joined.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeSampler(HostSample);

    impl HostSampler for FakeSampler {
        fn sample(&self) -> HostSample {
            self.0
        }
    }

    struct PanickingSampler;

    impl HostSampler for PanickingSampler {
        fn sample(&self) -> HostSample {
            panic!("sampler failed")
        }
    }

    fn sample(cpu: Option<u8>, memory: Option<u8>, gpu: Option<u8>) -> HostSample {
        HostSample {
            cpu_percent: cpu,
            memory_percent: memory,
            gpu_percent: gpu,
        }
    }

    #[test]
    fn a_reading_passes_through_unchanged() {
        let fake = FakeSampler(sample(Some(23), Some(35), Some(8)));
        assert_eq!(read(&fake), sample(Some(23), Some(35), Some(8)));
    }

    #[test]
    fn a_missing_gpu_stays_missing_and_the_rest_stay() {
        let fake = FakeSampler(sample(Some(23), Some(35), None));
        assert_eq!(read(&fake), sample(Some(23), Some(35), None));
    }

    #[test]
    fn values_above_100_are_held_at_100() {
        let fake = FakeSampler(sample(Some(180), Some(101), Some(100)));
        assert_eq!(read(&fake), sample(Some(100), Some(100), Some(100)));
    }

    #[test]
    fn the_placeholder_sampler_reports_nothing() {
        assert_eq!(read(&UnavailableSampler), HostSample::default());
    }

    #[test]
    fn the_wire_shape_is_camel_case_with_null_for_a_missing_value() {
        let json = serde_json::to_string(&sample(Some(23), None, Some(8))).unwrap_or_default();
        assert_eq!(
            json,
            r#"{"cpuPercent":23,"memoryPercent":null,"gpuPercent":8}"#
        );
    }

    #[test]
    fn a_panicking_sampler_does_not_escape_the_blocking_task() {
        let sampler: Arc<dyn HostSampler> = Arc::new(PanickingSampler);
        let joined =
            tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(move || {
                read(sampler.as_ref())
            }));
        assert_eq!(joined.unwrap_or_default(), HostSample::default());
    }
}
