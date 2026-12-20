use std::{env, os::unix::process::CommandExt, process::Command};

use gpui::{GpuSpecs, Window};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

// Debian 12's Mesa 22 lavapipe can configure a Vulkan surface but present
// empty X11 frames. Wayland works with the original Vulkan adapter. Retry before
// starting discovery or opening any user files.
fn needs_gl(gpu: &GpuSpecs, x11: bool) -> bool {
    x11 && gpu.is_software_emulated
        && gpu.driver_name == "llvmpipe"
        && gpu.driver_info.starts_with("Mesa 22.")
}

pub(super) fn check(window: &Window) {
    let Some(gpu) = window.gpu_specs() else { return };
    if env::var_os("BKS_DEBUG_GRAPHICS").is_some() {
        eprintln!(
            "GPUI renderer   {}   {}   {}   software={}",
            gpu.device_name, gpu.driver_name, gpu.driver_info, gpu.is_software_emulated
        );
    }
    let x11 = window.display_handle().is_ok_and(|display| {
        matches!(display.as_raw(), RawDisplayHandle::Xcb(_) | RawDisplayHandle::Xlib(_))
    });
    if needs_gl(&gpu, x11)
        && env::var_os("VK_DRIVER_FILES").is_none_or(|v| v != "/dev/null")
        && let Ok(program) = env::current_exe()
    {
        let error = Command::new(program)
            .args(env::args_os().skip(1))
            .env("VK_DRIVER_FILES", "/dev/null")
            .env("VK_ICD_FILENAMES", "/dev/null")
            .exec();
        eprintln!("Could not restart with OpenGL. {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_software_vulkan_needs_a_restart() {
        let mut spec = GpuSpecs {
            device_name: "llvmpipe (LLVM 15.0.6, 256 bits)".into(),
            driver_name: "llvmpipe".into(),
            driver_info: "Mesa 22.3.6 (LLVM 15.0.6)".into(),
            is_software_emulated: true,
        };
        assert!(needs_gl(&spec, true));
        assert!(!needs_gl(&spec, false));
        spec.is_software_emulated = false;
        assert!(!needs_gl(&spec, true));
        spec.is_software_emulated = true;
        spec.driver_info = "Mesa 26.3.2".into();
        assert!(!needs_gl(&spec, true));
        spec.driver_info = "4.5 (Core Profile) Mesa 22.3.6".into();
        spec.driver_name.clear();
        assert!(!needs_gl(&spec, true));
    }
}
