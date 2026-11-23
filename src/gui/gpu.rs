//! wgpu adapter 选择与报告。
//!
//! 规则（用户决定，见 `docs/eguichart-gpu-design.md` §9）：一律高性能，独显 → 集显 →
//! 虚拟 / 其他 → 系统软件 adapter（lavapipe / WARP / llvmpipe）。原生后端
//! （Metal / Vulkan / DX12）的硬件 adapter 优先于 GL 的（GL 上图表 GPU 后端缺顶点 storage buffer 与
//! 计算着色器，§2.20）。排序与 eguichart 的 headless 选卡共用 [`eguichart::gpu::adapter_rank`]。
//! 连软件 adapter 都没有时启动失败并给出明确报错，不保留第二套渲染后端。

use eframe::{egui_wgpu, wgpu};
use std::sync::{Arc, OnceLock};

/// 选中的 adapter，启动时写一次，关于页读取。
static SELECTED_ADAPTER: OnceLock<String> = OnceLock::new();

/// 选卡时看到的一块 adapter（纯数据，便于测试）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AdapterCandidate {
    /// 驱动报告的名称。
    pub name: String,
    /// 设备类型。
    pub device_type: wgpu::DeviceType,
    /// 后端。
    pub backend: wgpu::Backend,
    /// 能否在当前窗口 surface 上呈现；没有 surface 时视为能。
    pub surface_supported: bool,
}

impl AdapterCandidate {
    /// 从 wgpu adapter 读取。
    fn from_adapter(adapter: &wgpu::Adapter, surface: Option<&wgpu::Surface<'_>>) -> Self {
        let info = adapter.get_info();
        Self {
            name: info.name,
            device_type: info.device_type,
            backend: info.backend,
            surface_supported: surface.is_none_or(|surface| adapter.is_surface_supported(surface)),
        }
    }
}

/// 在候选里选一块：只看能呈现到窗口的，按 [`eguichart::gpu::adapter_rank`]（硬件原生后端 → 硬件 GL → 软件）、
/// 枚举顺序排序。
///
/// 例：`[集显 Metal, 独显 Metal]` -> 独显；`[独显 GL, 集显 Vulkan]` -> 集显 Vulkan；
/// `[CPU Vulkan(lavapipe)]` -> lavapipe；`[]` -> `None`。
pub(crate) fn select_adapter(candidates: &[AdapterCandidate]) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.surface_supported)
        .min_by_key(|(index, candidate)| {
            (
                eguichart::gpu::adapter_rank(candidate.device_type, candidate.backend),
                *index,
            )
        })
        .map(|(index, _)| index)
}

/// 人类可读的 adapter 描述，例如 `Intel(R) Iris(TM) Plus Graphics (IntegratedGpu, Metal)`。
pub(crate) fn describe(candidate: &AdapterCandidate) -> String {
    format!(
        "{} ({:?}, {:?})",
        candidate.name, candidate.device_type, candidate.backend
    )
}

/// 选卡失败时的报错文本。
pub(crate) fn no_adapter_message(candidates: &[AdapterCandidate]) -> String {
    let found = if candidates.is_empty() {
        "none".to_owned()
    } else {
        candidates
            .iter()
            .map(|candidate| {
                let mut text = describe(candidate);
                if !candidate.surface_supported {
                    text.push_str(" [cannot present to the window]");
                }
                text
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    format!(
        "gsdv needs a GPU adapter (hardware, or a software one such as lavapipe / WARP / llvmpipe), \
         but none can draw to the window. Adapters found: {found}. \
         Install a GPU driver, or Mesa (lavapipe/llvmpipe) on Linux."
    )
}

/// 启动时选中的 adapter 描述；还没选时为 `None`。
pub(crate) fn selected_adapter() -> Option<&'static str> {
    SELECTED_ADAPTER.get().map(String::as_str)
}

/// 启动时 wgpu 初始化失败（通常是没有任何可用 adapter）：写 stderr 并弹出原生对话框。
pub(crate) fn report_startup_failure(error: &str) {
    eprintln!("gsdv: cannot start the GPU renderer: {error}");
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("gsdv cannot start")
        .set_description(format!("gsdv could not start its GPU renderer.\n\n{error}"))
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// eframe 的 wgpu 配置：高性能偏好 + gsdv 的选卡规则。
pub(crate) fn wgpu_options() -> egui_wgpu::WgpuConfiguration {
    let mut create_new = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    create_new.power_preference = wgpu::PowerPreference::HighPerformance;
    create_new.native_adapter_selector = Some(Arc::new(
        |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
            let candidates: Vec<AdapterCandidate> = adapters
                .iter()
                .map(|adapter| AdapterCandidate::from_adapter(adapter, surface))
                .collect();
            for candidate in &candidates {
                log::info!("wgpu adapter available: {}", describe(candidate));
            }
            let Some(index) = select_adapter(&candidates) else {
                return Err(no_adapter_message(&candidates));
            };
            let description = describe(&candidates[index]);
            log::info!("wgpu adapter selected: {description}");
            eprintln!("gsdv: GPU adapter: {description}");
            let _ = SELECTED_ADAPTER.set(description);
            Ok(adapters[index].clone())
        },
    ));
    egui_wgpu::WgpuConfiguration {
        wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(create_new),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(
        name: &str,
        device_type: wgpu::DeviceType,
        backend: wgpu::Backend,
    ) -> AdapterCandidate {
        AdapterCandidate {
            name: name.to_owned(),
            device_type,
            backend,
            surface_supported: true,
        }
    }

    #[test]
    fn discrete_gpu_wins_over_integrated() {
        let candidates = [
            candidate(
                "iris",
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Metal,
            ),
            candidate(
                "radeon",
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Metal,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(1));
    }

    #[test]
    fn integrated_gpu_wins_over_software_adapter() {
        let candidates = [
            candidate("llvmpipe", wgpu::DeviceType::Cpu, wgpu::Backend::Vulkan),
            candidate(
                "intel",
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Vulkan,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(1));
    }

    #[test]
    fn software_adapter_is_used_when_it_is_the_only_one() {
        let candidates = [candidate(
            "WARP",
            wgpu::DeviceType::Cpu,
            wgpu::Backend::Dx12,
        )];
        assert_eq!(select_adapter(&candidates), Some(0));
    }

    #[test]
    fn native_backend_wins_over_gl_for_the_same_device() {
        let candidates = [
            candidate(
                "nvidia gl",
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Gl,
            ),
            candidate(
                "nvidia vk",
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Vulkan,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(1));
    }

    #[test]
    fn integrated_native_backend_wins_over_discrete_gl() {
        let candidates = [
            candidate(
                "nvidia gl",
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Gl,
            ),
            candidate(
                "intel vk",
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Vulkan,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(1));
    }

    #[test]
    fn hardware_gl_still_wins_over_software_adapter() {
        let candidates = [
            candidate("lavapipe", wgpu::DeviceType::Cpu, wgpu::Backend::Vulkan),
            candidate(
                "intel gl",
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Gl,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(1));
    }

    #[test]
    fn adapters_that_cannot_present_are_skipped() {
        let mut discrete = candidate(
            "headless",
            wgpu::DeviceType::DiscreteGpu,
            wgpu::Backend::Vulkan,
        );
        discrete.surface_supported = false;
        let candidates = [
            discrete,
            candidate(
                "intel",
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Vulkan,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(1));
    }

    #[test]
    fn enumeration_order_breaks_ties() {
        let candidates = [
            candidate(
                "gpu a",
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Vulkan,
            ),
            candidate(
                "gpu b",
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Vulkan,
            ),
        ];
        assert_eq!(select_adapter(&candidates), Some(0));
    }

    #[test]
    fn no_usable_adapter_yields_none_and_a_clear_message() {
        assert_eq!(select_adapter(&[]), None);
        assert!(no_adapter_message(&[]).contains("Adapters found: none"));
        let mut only = candidate("virgl", wgpu::DeviceType::VirtualGpu, wgpu::Backend::Gl);
        only.surface_supported = false;
        assert_eq!(select_adapter(std::slice::from_ref(&only)), None);
        assert!(no_adapter_message(&[only]).contains("cannot present"));
    }

    #[test]
    fn description_names_device_type_and_backend() {
        let text = describe(&candidate(
            "Intel(R) Iris(TM) Plus Graphics",
            wgpu::DeviceType::IntegratedGpu,
            wgpu::Backend::Metal,
        ));
        assert_eq!(
            text,
            "Intel(R) Iris(TM) Plus Graphics (IntegratedGpu, Metal)"
        );
    }
}
