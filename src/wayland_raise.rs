// SPDX-License-Identifier: GPL-3.0-or-later
//! Bringing the window to the front on Wayland (devlog 249): winit has no way
//! to use a token another program was given, so this asks the compositor over
//! winit's own connection.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

/// The window's surface. It must not be used after the window is gone:
/// `MarkdownApp::on_exit` drops it.
pub(crate) struct Raise {
    connection: Connection,
    surface: WlSurface,
}

struct Events;

impl Dispatch<WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(Events: XdgActivationV1);

impl Raise {
    /// `None` when the window is not a Wayland one.
    pub(crate) fn new(window: &(impl HasDisplayHandle + HasWindowHandle)) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = window.display_handle().ok()?.as_raw() else {
            return None;
        };
        let RawWindowHandle::Wayland(surface) = window.window_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: both pointers are winit's, for the window this app runs in.
        // They stay valid until the event loop ends, which `on_exit` comes
        // before.
        let (backend, id) = unsafe {
            let id = ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast());
            (
                Backend::from_foreign_display(display.display.as_ptr().cast()),
                id.ok()?,
            )
        };
        let connection = Connection::from_backend(backend);
        let surface = WlSurface::from_id(&connection, id).ok()?;
        Some(Self {
            connection,
            surface,
        })
    }

    pub(crate) fn with_token(&self, token: &str) -> Result<(), Box<dyn std::error::Error>> {
        let (globals, queue) = registry_queue_init::<Events>(&self.connection)?;
        let activation: XdgActivationV1 = globals.bind(&queue.handle(), 1..=1, ())?;
        activation.activate(token.to_owned(), &self.surface);
        activation.destroy();
        self.connection.flush()?;
        Ok(())
    }
}
