use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use eframe::egui_wgpu::{Callback, CallbackResources, CallbackTrait};
use eframe::wgpu;

const AMD_VENDOR: u32 = 0x1002;
// On AMD Windows driver 32.0.21045, a thread spun at 100% after the
// third drawn present and stopped around the 150th. Present 200 promptly.
const WARMUP_FRAMES: u32 = 200;

#[derive(Clone)]
pub(crate) struct PresentWarmup(Arc<Warmup>);

struct Warmup {
    ctx: egui::Context,
    remaining: AtomicU32,
}

impl PresentWarmup {
    pub(crate) fn for_adapter(adapter: &wgpu::AdapterInfo, ctx: &egui::Context) -> Option<Self> {
        (adapter.vendor == AMD_VENDOR).then(|| Self(Arc::new(Warmup {
            ctx: ctx.clone(),
            remaining: AtomicU32::new(WARMUP_FRAMES),
        })))
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.0.remaining.load(Ordering::Relaxed) == 0
    }

    pub(crate) fn count_frame(&self, ui: &egui::Ui) {
        ui.painter().add(Callback::new_paint_callback(ui.clip_rect(), self.clone()));
    }
}

impl CallbackTrait for PresentWarmup {
    fn paint(&self, _: egui::PaintCallbackInfo, _: &mut wgpu::RenderPass<'static>, _: &CallbackResources) {
        // eframe runs paint only after acquiring a surface image. Counting
        // UI passes instead would include frames that never reach Present.
        match self.0.remaining.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)) {
            Ok(1) => log::debug!(target: "requiem::perf", "AMD startup presents complete after {WARMUP_FRAMES} drawn frames"),
            Ok(_) => self.0.ctx.request_repaint(),
            Err(_) => {}
        }
    }
}
