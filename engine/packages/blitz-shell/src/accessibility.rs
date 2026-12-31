use crate::{BlitzShellEvent, event::BlitzShellProxy};
use accesskit::Rect;
use accesskit_xplat::{Adapter, EventHandler, WindowEvent as AccessKitEvent};
use blitz_dom::BaseDocument;
use raw_window_handle::HasWindowHandle;
use std::sync::Arc;
use winit_core::{
    event::WindowEvent,
    window::{Window, WindowId},
};

/// On Linux the adapter is a thread with its own connection to D-Bus. It is only started with
/// [`View::start_accessibility`](crate::View::start_accessibility), when there is a reader.
const IS_LAZY: bool = cfg!(all(
    unix,
    not(any(target_vendor = "apple", target_os = "android"))
));

/// State of the accessibility node tree and platform adapter.
pub struct AccessibilityState {
    adapter: Option<Adapter>,
}

struct Handler {
    window_id: WindowId,
    proxy: BlitzShellProxy,
}
impl EventHandler for Handler {
    fn handle_accesskit_event(&self, event: AccessKitEvent) {
        self.proxy.send_event(BlitzShellEvent::Accessibility {
            window_id: self.window_id,
            data: Arc::new(event),
        });
    }
}

impl AccessibilityState {
    pub fn new(window: &dyn Window, proxy: BlitzShellProxy) -> Self {
        let mut state = Self { adapter: None };
        if !IS_LAZY {
            state.start(window, proxy);
        }
        state
    }

    /// Connect to the screen readers of the system
    pub fn start(&mut self, window: &dyn Window, proxy: BlitzShellProxy) {
        if self.adapter.is_some() {
            return;
        }
        let window_id = window.id();
        let mut adapter = Adapter::with_combined_handler(
            #[cfg(target_os = "android")]
            &crate::current_android_app(),
            #[cfg(not(target_os = "android"))]
            window.window_handle().unwrap().as_raw(),
            Arc::new(Handler { window_id, proxy }),
        );
        if IS_LAZY {
            adapter.set_focus(window.has_focus());
        }
        self.adapter = Some(adapter);
    }

    pub fn update_tree(&mut self, doc: &BaseDocument) {
        if let Some(adapter) = &mut self.adapter {
            adapter.update_if_active(|| doc.build_accessibility_tree());
        }
    }

    /// Allows reacting to window events.
    ///
    /// This must be called whenever a new window event is received
    /// and before it is handled by the application.
    pub fn process_window_event(&mut self, window: &dyn Window, event: &WindowEvent) {
        let Some(adapter) = &mut self.adapter else {
            return;
        };
        match event {
            WindowEvent::Focused(is_focused) => {
                adapter.set_focus(*is_focused);
            }
            WindowEvent::Moved(_) | WindowEvent::SurfaceResized(_) => {
                let outer_position: (_, _) = window
                    .outer_position()
                    .unwrap_or_default()
                    .cast::<f64>()
                    .into();
                let outer_size: (_, _) = window.outer_size().cast::<f64>().into();
                let inner_position: (_, _) = window.surface_position().cast::<f64>().into();
                let inner_size: (_, _) = window.surface_size().cast::<f64>().into();

                adapter.set_window_bounds(
                    Rect::from_origin_size(outer_position, outer_size),
                    Rect::from_origin_size(inner_position, inner_size),
                )
            }
            _ => (),
        }
    }
}
