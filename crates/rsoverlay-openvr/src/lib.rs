//! RSOverlay's OpenVR layer, on top of the shared
//! [`rsvr_openvr`](https://github.com/rsvr-apps/rsvr-openvr) crate.
//!
//! rsvr-openvr loads `openvr_api` at runtime (next to the exe, the library
//! path, then SteamVR's own install), so:
//! - the repo builds without any OpenVR SDK installed,
//! - desktop preview mode does not need the library,
//! - VR mode fails gracefully with a clear error if the runtime is missing.
//!
//! This crate keeps the app-shaped API (mouse events, controllers,
//! batteries, room pause, …) and the exact interface versions RSOverlay
//! was verified with: IVROverlay_024, IVRSystem_022, IVRApplications_007
//! and IVRInput_010 from SDK 1.14.15; IVRCompositor_029 and
//! IVRSettings_003 from the current SDK.

pub mod room_pause;

use rsvr_openvr::legacy::v1_14_15 as v1;
use rsvr_openvr::sys::legacy::v1_14_15 as osys;
use rsvr_openvr::{AppType, Context};
use thiserror::Error;

pub use osys::Texture_t;
pub use rsvr_openvr::sys;
pub use rsvr_openvr::sys::{HmdMatrix34_t, VROverlayHandle_t};

#[derive(Debug, Error)]
pub enum OpenVrError {
    #[error("could not load openvr_api dynamic library: {0}")]
    LoadLib(String),
    #[error("OpenVR runtime not installed")]
    RuntimeMissing,
    #[error("No HMD present")]
    NoHmd,
    #[error("VR_InitInternal failed with code {0}: {}", init_error_hint(*.0))]
    InitFailed(i32),
    #[error("OpenVR interface not available (code {0})")]
    InterfaceMissing(i32),
    #[error("OpenVR {op} failed: {source}")]
    Call { op: &'static str, source: rsvr_openvr::Error },
    #[error("Invalid overlay key: contains nul byte")]
    InvalidKey,
}

impl OpenVrError {
    /// Map an rsvr-openvr error from the call `op`.
    fn from_vr(op: &'static str) -> impl FnOnce(rsvr_openvr::Error) -> Self {
        move |e| match e {
            rsvr_openvr::Error::Nul(_) => Self::InvalidKey,
            rsvr_openvr::Error::InterfaceUnavailable { error, .. } => Self::InterfaceMissing(error.0),
            rsvr_openvr::Error::Init(e) => Self::InitFailed(e.0),
            source => Self::Call { op, source },
        }
    }
}

/// Plain-language reasons for the EVRInitError codes users actually hit.
pub fn init_error_hint(code: i32) -> &'static str {
    match code {
        108 => "no headset found — is it plugged in and powered on?",
        110 => "SteamVR isn't running — start SteamVR first",
        126 => "headset not detected by SteamVR",
        200 => "headset driver failed to load",
        205 => "headset is in use by another runtime",
        206 => "headset needs room setup — run SteamVR room setup",
        208 | 213 => "headset display not found — check the cable / display port",
        215 => "wireless headset not connected — wake it / reconnect it, then retry",
        301 => "SteamVR is still starting up — retry in a moment",
        _ => "see SteamVR's status window for details",
    }
}

/// A Vulkan image for [`Overlay::set_texture_vulkan`]: raw handles
/// (`VkImage` as u64, dispatchable handles as pointers), size and
/// `VkFormat` as its number.
#[derive(Copy, Clone, Debug)]
pub struct VulkanImage {
    pub image: u64,
    pub device: *mut std::os::raw::c_void,
    pub physical_device: *mut std::os::raw::c_void,
    pub instance: *mut std::os::raw::c_void,
    pub queue: *mut std::os::raw::c_void,
    pub queue_family_index: u32,
    pub width: u32,
    pub height: u32,
    pub format: u32,
}

/// SteamVR's extension answer: names separated by spaces, nul-terminated.
pub fn parse_extension_list(buf: &[u8]) -> Vec<String> {
    let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).split_whitespace().map(str::to_owned).collect()
}

/// Public (current SDK) matrix → the 1.14.15 type the old tables take.
/// Same layout; only the Rust type differs.
fn old(m: &HmdMatrix34_t) -> osys::HmdMatrix34_t {
    osys::HmdMatrix34_t { m: m.m }
}

/// 1.14.15 matrix → the public current-SDK type.
fn new(m: osys::HmdMatrix34_t) -> HmdMatrix34_t {
    HmdMatrix34_t { m: m.m }
}

/// Safe RAII handle to the OpenVR runtime. Shuts down on drop.
pub struct OpenVr {
    ctx: Context,
}

impl OpenVr {
    /// Load `openvr_api` and initialize the runtime as an Overlay application.
    pub fn init() -> Result<Self, OpenVrError> {
        let rt = sys::Runtime::load().map_err(|e| OpenVrError::LoadLib(e.to_string()))?;
        if let Some(p) = rt.library_path() {
            tracing::info!("loaded {}", p.display());
        }
        if !rt.is_runtime_installed() {
            return Err(OpenVrError::RuntimeMissing);
        }
        if !rt.is_hmd_present() {
            return Err(OpenVrError::NoHmd);
        }
        let ctx = Context::init_with(rt, AppType::Overlay).map_err(OpenVrError::from_vr("VR_Init"))?;
        Ok(Self { ctx })
    }

    /// The rsvr-openvr connection, for anything this layer doesn't wrap.
    pub fn context(&self) -> &Context {
        &self.ctx
    }

    fn get<'c, W: rsvr_openvr::Wrapper<'c>>(&'c self, op: &'static str) -> Result<W, OpenVrError> {
        self.ctx.get::<W>().map_err(OpenVrError::from_vr(op))
    }

    /// Acquire IVROverlay_024.
    pub fn overlay(&self) -> Result<Overlay<'_>, OpenVrError> {
        Ok(Overlay { ov: self.get("IVROverlay_024")? })
    }

    /// Acquire IVRSystem_022 (tracked devices + properties).
    pub fn system(&self) -> Result<System<'_>, OpenVrError> {
        Ok(System { sys: self.get("IVRSystem_022")? })
    }

    /// Acquire IVRCompositor_029 (frame timing). `Err` = no frame stats
    /// on this runtime.
    pub fn compositor(&self) -> Result<Compositor<'_>, OpenVrError> {
        Ok(Compositor { c: self.get("IVRCompositor_029")? })
    }

    fn settings(&self) -> Option<rsvr_openvr::Settings<'_>> {
        self.get("IVRSettings_003").ok()
    }

    /// The room boundary's walls (SteamVR's live collision bounds), each
    /// one wall's four corners in the standing frame. Read only: nothing
    /// here changes the room setup. `None`: no boundary set up, or the
    /// runtime doesn't say.
    pub fn boundary_walls(&self) -> Option<Vec<[[f32; 3]; 4]>> {
        let setup: rsvr_openvr::ChaperoneSetup<'_> = self.get("IVRChaperoneSetup_006").ok()?;
        let quads = setup.get_live_collision_bounds_info().ok()??;
        Some(quads.iter().map(|q| std::array::from_fn(|i| q.vCorners[i].v)).collect())
    }

    /// Ask SteamVR to keep its boundary shown (`false`: back to normal).
    pub fn force_boundary_visible(&self, on: bool) {
        if let Ok(c) = self.get::<rsvr_openvr::Chaperone<'_>>("IVRChaperone_004") {
            let _ = c.force_bounds_visible(on);
        }
    }
}

/// SteamVR laser-mouse event on one of our overlays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseEvent {
    pub kind: MouseKind,
    /// Mouse-scale units, y down from the top.
    pub x: f32,
    pub y: f32,
    /// 1 left, 2 right, 4 middle.
    pub button: u32,
    /// The controller doing it.
    pub device: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseKind {
    Move,
    Down,
    Up,
    /// SteamVR's laser entered / left this overlay.
    Enter,
    Leave,
    /// Smooth scroll (x, y delta) from the stick / touchpad.
    Scroll(f32, f32),
}

/// One compositor frame, as far as performance stats need it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSample {
    /// SteamVR's frame counter.
    pub index: u32,
    /// Time between the game's frames, ms.
    pub interval_ms: f32,
    /// GPU time for the frame (game + compositor), ms.
    pub gpu_ms: f32,
    /// CPU time for the frame: the game's from new poses to submit, plus
    /// the compositor's (what SteamVR's own timing graph shows), ms.
    pub cpu_ms: f32,
    /// Times the compositor showed this frame (> 1 = reprojected).
    pub presents: u32,
    pub dropped: u32,
}

/// The counters of `Compositor_CumulativeStats` that session stats use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CumulativeStats {
    /// The game the counters belong to (0 = none).
    pub pid: u32,
    pub presents: u32,
    pub dropped: u32,
    pub reprojected: u32,
}

pub struct Compositor<'a> {
    c: rsvr_openvr::Compositor<'a>,
}

impl Compositor<'_> {
    /// Instance extensions SteamVR needs on the app's `VkInstance`.
    pub fn vulkan_instance_extensions(&self) -> Vec<String> {
        self.c.get_vulkan_instance_extensions_required().map(|s| parse_extension_list(s.as_bytes())).unwrap_or_default()
    }

    /// Device extensions SteamVR needs on a `VkDevice` made from
    /// `physical_device`.
    ///
    /// # Safety
    /// `physical_device` must be a live `VkPhysicalDevice` handle.
    pub unsafe fn vulkan_device_extensions(&self, physical_device: *mut std::os::raw::c_void) -> Vec<String> {
        // SAFETY: the caller's contract.
        unsafe { self.c.get_vulkan_device_extensions_required(physical_device.cast()) }
            .map(|s| parse_extension_list(s.as_bytes()))
            .unwrap_or_default()
    }

    /// The tracking space the game set (its last poses are in it):
    /// 0 seated, 1 standing, 2 raw.
    pub fn tracking_space(&self) -> i32 {
        self.c.get_tracking_space().map_or(1, |o| o.0)
    }

    /// The pose SteamVR last rendered device `index` with: where its
    /// controller-attached overlays (our beam) were actually drawn. In
    /// the game's tracking space ([`Self::tracking_space`]).
    pub fn last_render_pose(&self, index: u32) -> Option<HmdMatrix34_t> {
        let (render, _game) = self.c.get_last_pose_for_tracked_device_index(index).ok()?;
        render.bPoseIsValid.then_some(render.mDeviceToAbsoluteTracking)
    }

    /// SteamVR's cumulative frame counters for the running game.
    pub fn cumulative_stats(&self) -> CumulativeStats {
        let s = self.c.get_cumulative_stats().unwrap_or_default();
        CumulativeStats { pid: s.m_nPid, presents: s.m_nNumFramePresents, dropped: s.m_nNumDroppedFrames, reprojected: s.m_nNumReprojectedFrames }
    }

    /// The last `n` frames, at most 128.
    pub fn frame_samples(&self, n: u32) -> Vec<FrameSample> {
        let n = n.clamp(1, 128);
        let size = std::mem::size_of::<sys::Compositor_FrameTiming>() as u32;
        let mut buf = vec![sys::Compositor_FrameTiming { m_nSize: size, ..Default::default() }; n as usize];
        let got = self.c.get_frame_timings(&mut buf).unwrap_or(0).min(n) as usize;
        buf[..got]
            .iter()
            .map(|t| FrameSample {
                index: t.m_nFrameIndex,
                interval_ms: t.m_flClientFrameIntervalMs,
                gpu_ms: t.m_flTotalRenderGpuMs,
                cpu_ms: (t.m_flNewFrameReadyMs - t.m_flNewPosesReadyMs).max(0.0) + t.m_flCompositorRenderCpuMs.max(0.0),
                presents: t.m_nNumFramePresents,
                dropped: t.m_nNumDroppedFrames,
            })
            .collect()
    }
}

pub struct Overlay<'a> {
    ov: v1::Overlay<'a>,
}

impl Overlay<'_> {
    pub fn create(&self, key: &str, name: &str) -> Result<VROverlayHandle_t, OpenVrError> {
        self.ov.create_overlay(key, name).map_err(OpenVrError::from_vr("CreateOverlay"))
    }

    pub fn destroy(&self, handle: VROverlayHandle_t) -> Result<(), OpenVrError> {
        room_pause::forget(handle);
        self.ov.destroy_overlay(handle).map_err(OpenVrError::from_vr("DestroyOverlay"))
    }

    pub fn show(&self, handle: VROverlayHandle_t) -> Result<(), OpenVrError> {
        self.ov.show_overlay(handle).map_err(OpenVrError::from_vr("ShowOverlay"))
    }

    pub fn hide(&self, handle: VROverlayHandle_t) -> Result<(), OpenVrError> {
        self.ov.hide_overlay(handle).map_err(OpenVrError::from_vr("HideOverlay"))
    }

    /// Block / unblock the game's controller input while this overlay is
    /// visible (`MakeOverlaysInteractiveIfVisible`).
    pub fn set_input_capture(&self, handle: VROverlayHandle_t, on: bool) -> Result<(), OpenVrError> {
        self.ov
            .set_overlay_flag(handle, osys::VROverlayFlags::VROverlayFlags_MakeOverlaysInteractiveIfVisible, on)
            .map_err(OpenVrError::from_vr("SetOverlayFlag"))
    }

    /// Let SteamVR's own laser pointer drive this overlay: SteamVR draws
    /// the beam and cursor in the compositor and sends mouse events in
    /// `w` x `h` units (see [`Overlay::mouse_events`]). Active outside
    /// the SteamVR menu only while [`Overlay::set_input_capture`] is on.
    pub fn set_mouse_input(&self, handle: VROverlayHandle_t, w: f32, h: f32) -> Result<(), OpenVrError> {
        self.ov
            .set_overlay_input_method(handle, osys::VROverlayInputMethod::VROverlayInputMethod_Mouse)
            .map_err(OpenVrError::from_vr("SetOverlayInputMethod"))?;
        self.ov.set_overlay_mouse_scale(handle, &osys::HmdVector2_t { v: [w, h] }).map_err(OpenVrError::from_vr("SetOverlayMouseScale"))?;
        self.ov
            .set_overlay_flag(handle, osys::VROverlayFlags::VROverlayFlags_SendVRSmoothScrollEvents, true)
            .map_err(OpenVrError::from_vr("SetOverlayFlag"))
    }

    /// Stop SteamVR's laser from hitting this overlay (faded / hidden
    /// panels must not be an invisible wall in front of others).
    pub fn set_mouse_off(&self, handle: VROverlayHandle_t) -> Result<(), OpenVrError> {
        self.ov
            .set_overlay_input_method(handle, osys::VROverlayInputMethod::VROverlayInputMethod_None)
            .map_err(OpenVrError::from_vr("SetOverlayInputMethod"))
    }

    /// Drain SteamVR's laser-mouse events for this overlay. Positions are
    /// in the mouse-scale units, y down from the top (SteamVR sends y up
    /// from the bottom; flipped here with `h`).
    pub fn mouse_events(&self, handle: VROverlayHandle_t, h: f32) -> Vec<MouseEvent> {
        use sys::EVREventType as E;
        let mut out = Vec::new();
        while let Ok(Some(ev)) = self.ov.poll_next_overlay_event(handle) {
            // Copy out first: VREvent_t is packed on Linux.
            let (ty, device, data) = (ev.eventType, ev.trackedDeviceIndex, ev.data);
            // SAFETY: plain-data union; VREvent_Mouse_t { x, y, button }
            // and VREvent_Scroll_t { xdelta, ydelta, .. } share the start,
            // and any bit pattern is a valid f32 / u32.
            let (m, s) = unsafe { (data.mouse, data.scroll) };
            // Event ids are global: matched against the current SDK's list.
            let kind = match E(ty as i32) {
                E::VREvent_MouseMove => MouseKind::Move,
                E::VREvent_MouseButtonDown => MouseKind::Down,
                E::VREvent_MouseButtonUp => MouseKind::Up,
                E::VREvent_FocusEnter => MouseKind::Enter,
                E::VREvent_FocusLeave => MouseKind::Leave,
                E::VREvent_ScrollSmooth => MouseKind::Scroll(s.xdelta, s.ydelta),
                _ => continue,
            };
            out.push(MouseEvent { kind, x: m.x, y: h - m.y, button: m.button, device });
        }
        out
    }

    /// Where the laser can hit this overlay: rectangles in mouse-scale
    /// units (x, y, w, h). `y_from_top`: SteamVR's header doesn't say
    /// which way y runs for masks, so the caller passes the convention
    /// it verified (see `vr_logic::MaskCalibration`); y is converted
    /// here. Empty = no mask (the whole overlay). At most 32.
    pub fn set_hit_mask(&self, handle: VROverlayHandle_t, rects: &[[f32; 4]], h: f32, y_from_top: bool) -> Result<(), OpenVrError> {
        let prims: Vec<osys::VROverlayIntersectionMaskPrimitive_t> = rects
            .iter()
            .take(32)
            .map(|&[x, y, w, rh]| osys::VROverlayIntersectionMaskPrimitive_t {
                m_nPrimitiveType: osys::EVROverlayIntersectionMaskPrimitiveType::OverlayIntersectionPrimitiveType_Rectangle,
                m_Primitive: osys::VROverlayIntersectionMaskPrimitive_Data_t {
                    m_Rectangle: osys::IntersectionMaskRectangle_t {
                        m_flTopLeftX: x,
                        m_flTopLeftY: if y_from_top { y } else { h - y - rh },
                        m_flWidth: w,
                        m_flHeight: rh,
                    },
                },
            })
            .collect();
        // An empty slice goes over as (null, 0): clears the mask.
        self.ov.set_overlay_intersection_mask(handle, &prims).map_err(OpenVrError::from_vr("SetOverlayIntersectionMask"))
    }

    /// World pose of a point on the overlay, in mouse-scale units with
    /// y from the top (converted to SteamVR's lower-left origin here).
    pub fn point_pose(&self, handle: VROverlayHandle_t, x: f32, y: f32, h: f32) -> Option<HmdMatrix34_t> {
        self.ov
            .get_transform_for_overlay_coordinates(handle, osys::ETrackingUniverseOrigin::TrackingUniverseStanding, osys::HmdVector2_t { v: [x, h - y] })
            .ok()
            .map(|m| room_pause::pose_in(new(m)))
    }

    /// Click tick on whichever controller SteamVR's laser is on.
    pub fn laser_haptic(&self, handle: VROverlayHandle_t, seconds: f32, amplitude: f32) {
        let _ = self.ov.trigger_laser_mouse_haptic_vibration(handle, seconds, 160.0, amplitude.clamp(0.0, 1.0));
    }

    /// Place an overlay relative to another overlay (its centre, +Z its
    /// face); moves with it, wherever that one is attached.
    pub fn set_transform_overlay_relative(&self, handle: VROverlayHandle_t, parent: VROverlayHandle_t, m: &HmdMatrix34_t) -> Result<(), OpenVrError> {
        room_pause::forget(handle);
        self.ov
            .set_overlay_transform_overlay_relative(handle, parent, &old(m))
            .map_err(OpenVrError::from_vr("SetOverlayTransformOverlayRelative"))
    }

    /// SteamVR's own dashboard (system menu) is open.
    pub fn is_dashboard_visible(&self) -> bool {
        self.ov.is_dashboard_visible().unwrap_or(false)
    }

    /// Multiply the overlay's colour in the compositor (0..=1 per
    /// channel). Used for night light — zero render cost on our side.
    pub fn set_color(&self, handle: VROverlayHandle_t, rgb: [f32; 3]) -> Result<(), OpenVrError> {
        self.ov.set_overlay_color(handle, rgb[0], rgb[1], rgb[2]).map_err(OpenVrError::from_vr("SetOverlayColor"))
    }

    pub fn set_alpha(&self, handle: VROverlayHandle_t, alpha: f32) -> Result<(), OpenVrError> {
        self.ov.set_overlay_alpha(handle, alpha).map_err(OpenVrError::from_vr("SetOverlayAlpha"))
    }

    /// Parent the overlay to a tracked device (controller / HMD); `m`
    /// is the device-local transform. The compositor follows the device
    /// every frame — no per-frame updates needed from us.
    pub fn set_transform_device_relative(&self, handle: VROverlayHandle_t, device: u32, m: &HmdMatrix34_t) -> Result<(), OpenVrError> {
        room_pause::forget(handle);
        self.ov
            .set_overlay_transform_tracked_device_relative(handle, device, &old(m))
            .map_err(OpenVrError::from_vr("SetOverlayTransformTrackedDeviceRelative"))
    }

    /// Texel width:height. Lets a strip overlay keep a constant
    /// thickness while its width (length) changes every frame.
    pub fn set_texel_aspect(&self, handle: VROverlayHandle_t, aspect: f32) -> Result<(), OpenVrError> {
        self.ov.set_overlay_texel_aspect(handle, aspect).map_err(OpenVrError::from_vr("SetOverlayTexelAspect"))
    }

    /// Higher draws on top among overlapping overlays.
    pub fn set_sort_order(&self, handle: VROverlayHandle_t, order: u32) -> Result<(), OpenVrError> {
        self.ov.set_overlay_sort_order(handle, order).map_err(OpenVrError::from_vr("SetOverlaySortOrder"))
    }

    pub fn set_curvature(&self, handle: VROverlayHandle_t, curvature: f32) -> Result<(), OpenVrError> {
        self.ov.set_overlay_curvature(handle, curvature.clamp(0.0, 1.0)).map_err(OpenVrError::from_vr("SetOverlayCurvature"))
    }

    /// Cast a ray (standing-space origin + direction) at the overlay.
    /// Returns the hit UV (as OpenVR reports it) and distance in metres.
    /// The compositor accounts for curvature and texture bounds.
    pub fn intersect(&self, handle: VROverlayHandle_t, origin: [f32; 3], dir: [f32; 3]) -> Option<([f32; 2], f32)> {
        // The ray is in the virtual room; SteamVR's overlays are live.
        let (origin, dir) = match room_pause::current() {
            Some(d) => (d.point_to_live(origin), d.dir_to_live(dir)),
            None => (origin, dir),
        };
        let params = osys::VROverlayIntersectionParams_t {
            vSource: osys::HmdVector3_t { v: origin },
            vDirection: osys::HmdVector3_t { v: dir },
            eOrigin: osys::ETrackingUniverseOrigin::TrackingUniverseStanding,
        };
        let out = self.ov.compute_overlay_intersection(handle, &params).ok()??;
        Some((out.vUVs.v, out.fDistance))
    }

    pub fn set_width(&self, handle: VROverlayHandle_t, meters: f32) -> Result<(), OpenVrError> {
        self.ov.set_overlay_width_in_meters(handle, meters).map_err(OpenVrError::from_vr("SetOverlayWidthInMeters"))
    }

    pub fn set_transform_absolute(&self, handle: VROverlayHandle_t, m: &HmdMatrix34_t) -> Result<(), OpenVrError> {
        // `m` is in the virtual room (see `room_pause`); remembered so it
        // can be sent again when the correction changes.
        let live = room_pause::place(handle, m);
        self.send_absolute(handle, &live)
    }

    fn send_absolute(&self, handle: VROverlayHandle_t, m: &HmdMatrix34_t) -> Result<(), OpenVrError> {
        self.ov
            .set_overlay_transform_absolute(handle, osys::ETrackingUniverseOrigin::TrackingUniverseStanding, &old(m))
            .map_err(OpenVrError::from_vr("SetOverlayTransformAbsolute"))
    }

    /// Send every absolute placement again (the room pause changed, so
    /// SteamVR's idea of where they are no longer matches).
    pub(crate) fn resend_absolute(&self) {
        for (handle, live) in room_pause::placements() {
            let _ = self.send_absolute(handle, &live);
        }
    }

    fn set_texture(&self, handle: VROverlayHandle_t, tex: &Texture_t, op: &'static str) -> Result<(), OpenVrError> {
        self.ov.set_overlay_texture(handle, tex).map_err(OpenVrError::from_vr(op))
    }

    /// Submit a DirectX 11 shared texture to the overlay.
    ///
    /// # Safety
    /// `d3d11_texture_ptr` must be a valid `ID3D11Texture2D*` whose lifetime
    /// extends past this call. OpenVR will take an internal reference.
    pub unsafe fn set_texture_d3d11(&self, handle: VROverlayHandle_t, d3d11_texture_ptr: *mut std::os::raw::c_void) -> Result<(), OpenVrError> {
        let tex = Texture_t { handle: d3d11_texture_ptr, eType: osys::ETextureType::TextureType_DirectX, eColorSpace: osys::EColorSpace::ColorSpace_Auto };
        self.set_texture(handle, &tex, "SetOverlayTexture")
    }

    /// Submit a Direct3D 12 texture to the overlay.
    ///
    /// # Safety
    /// `resource_ptr` must be a valid `ID3D12Resource*` whose lifetime
    /// extends past this call. `command_queue_ptr` must be the
    /// `ID3D12CommandQueue*` the resource was most recently rendered on
    /// — OpenVR synchronizes with that queue before sampling.
    pub unsafe fn set_texture_d3d12(
        &self,
        handle: VROverlayHandle_t,
        resource_ptr: *mut std::os::raw::c_void,
        command_queue_ptr: *mut std::os::raw::c_void,
    ) -> Result<(), OpenVrError> {
        // D3D12TextureData_t is what OpenVR actually reads from
        // `Texture_t.handle` when eType == DirectX12.
        let data = osys::D3D12TextureData_t { m_pResource: resource_ptr.cast(), m_pCommandQueue: command_queue_ptr.cast(), m_nNodeMask: 0 };
        let tex = Texture_t {
            handle: &data as *const _ as *mut std::os::raw::c_void,
            eType: osys::ETextureType::TextureType_DirectX12,
            eColorSpace: osys::EColorSpace::ColorSpace_Auto,
        };
        self.set_texture(handle, &tex, "SetOverlayTexture (D3D12)")
    }

    /// Submit a Vulkan image to the overlay (Linux).
    ///
    /// # Safety
    /// Every handle in `img` must be live and belong together (image made
    /// on `device`, `queue` from `device`, `instance` the device's
    /// instance); the image must be in `TRANSFER_SRC_OPTIMAL`, created
    /// with `TRANSFER_SRC | SAMPLED` usage, and all rendering to it
    /// already submitted to `queue`. The runtime may use `queue` and read
    /// the image during this call.
    pub unsafe fn set_texture_vulkan(&self, handle: VROverlayHandle_t, img: &VulkanImage) -> Result<(), OpenVrError> {
        let data = osys::VRVulkanTextureData_t {
            m_nImage: img.image,
            m_pDevice: img.device.cast(),
            m_pPhysicalDevice: img.physical_device.cast(),
            m_pInstance: img.instance.cast(),
            m_pQueue: img.queue.cast(),
            m_nQueueFamilyIndex: img.queue_family_index,
            m_nWidth: img.width,
            m_nHeight: img.height,
            m_nFormat: img.format,
            m_nSampleCount: 1,
        };
        let tex = Texture_t {
            handle: &data as *const _ as *mut std::os::raw::c_void,
            eType: osys::ETextureType::TextureType_Vulkan,
            eColorSpace: osys::EColorSpace::ColorSpace_Auto,
        };
        self.set_texture(handle, &tex, "SetOverlayTexture (Vulkan)")
    }

    pub fn clear_texture(&self, handle: VROverlayHandle_t) -> Result<(), OpenVrError> {
        self.ov.clear_overlay_texture(handle).map_err(OpenVrError::from_vr("ClearOverlayTexture"))
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Hand {
    Left,
    Right,
}

/// One hand controller's pointing ray + inputs for this frame.
#[derive(Copy, Clone, Debug)]
pub struct Controller {
    pub index: u32,
    pub hand: Hand,
    /// Standing-space ray origin (metres) and unit direction.
    pub origin: [f32; 3],
    pub dir: [f32; 3],
    /// Trigger pull 0..=1.
    pub trigger: f32,
    /// Thumbstick / trackpad (x, y), each -1..=1.
    pub stick: [f32; 2],
    /// Full device-to-standing pose (for grabbing panels).
    pub pose: HmdMatrix34_t,
    /// Application-menu button (B on Index, menu on wands).
    pub menu: bool,
    pub grip: bool,
}

/// Pointing ray of a tracked pose: origin = translation column,
/// direction = the device's −Z axis (OpenVR's "forward").
pub fn ray_from_pose(m: &HmdMatrix34_t) -> ([f32; 3], [f32; 3]) {
    let m = &m.m;
    let origin = [m[0][3], m[1][3], m[2][3]];
    let d = [-m[0][2], -m[1][2], -m[2][2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(f32::EPSILON);
    (origin, [d[0] / len, d[1] / len, d[2] / len])
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Hmd,
    LeftHand,
    RightHand,
    /// Controller with no hand role assigned (e.g. a gamepad).
    Controller,
    Tracker,
}

/// One battery-reporting tracked device.
#[derive(Clone, Debug)]
pub struct DeviceBattery {
    pub index: u32,
    pub kind: DeviceKind,
    pub model: String,
    /// 0.0..=1.0, as OpenVR reports it.
    pub fraction: f32,
    pub charging: bool,
    /// A tracker or controller SteamVR has no battery level for (owner:
    /// one of three VIVE Trackers reported none and simply wasn't listed).
    pub unknown: bool,
    /// The driver's own icon for this device ("{driver}/icons/….png").
    pub icon: Option<String>,
    /// The device's driver resource root ("indexcontroller", …).
    pub resource_root: Option<String>,
}

use osys::ETrackedDeviceProperty as P;

pub struct System<'a> {
    sys: v1::System<'a>,
}

impl System<'_> {
    /// The `VkPhysicalDevice` handle the headset is attached to (so a
    /// Vulkan app on a multi-GPU machine renders on the right GPU), if
    /// SteamVR says.
    ///
    /// # Safety
    /// `instance` must be a live `VkInstance` handle.
    pub unsafe fn vulkan_output_device(&self, instance: *mut std::os::raw::c_void) -> Option<u64> {
        // SAFETY: the caller's contract.
        let dev = unsafe { self.sys.get_output_device(osys::ETextureType::TextureType_Vulkan, instance.cast()) }.ok()?;
        (dev != 0).then_some(dev)
    }

    /// Drain the system event queue; true when SteamVR asked every app
    /// to quit (it's shutting down). The quit is acknowledged here, so
    /// the caller just has to exit promptly.
    pub fn quit_requested(&self) -> bool {
        let mut quit = false;
        while let Ok(Some(ev)) = self.sys.poll_next_event() {
            let ty = ev.eventType;
            if sys::EVREventType(ty as i32) == sys::EVREventType::VREvent_Quit {
                quit = true;
            }
        }
        if quit {
            let _ = self.sys.acknowledge_quit_exiting();
        }
        quit
    }

    /// How many rendered pixels one radian covers at the centre of the
    /// left eye's view: SteamVR's render width (with its resolution
    /// setting applied) over the eye's tangent-space width. Panels sized
    /// in texels to match look as sharp as the headset can show.
    pub fn pixels_per_radian(&self) -> Option<f32> {
        let (w, _h) = self.sys.get_recommended_render_target_size().ok()?;
        let (l, r, _top, _bottom) = self.sys.get_projection_raw(osys::EVREye::Eye_Left).ok()?;
        let span = r - l;
        (w > 0 && span.is_finite() && span > 0.1).then(|| w as f32 / span)
    }

    /// The headset's pose in raw, uncalibrated space (playspace offsets and
    /// recenters don't move it), only while tracking is fully OK. One pose
    /// fetched.
    pub fn raw_hmd_pose(&self) -> Option<[[f32; 4]; 3]> {
        let mut pose = [osys::TrackedDevicePose_t::default()];
        self.sys.get_device_to_absolute_tracking_pose(osys::ETrackingUniverseOrigin::TrackingUniverseRawAndUncalibrated, 0.0, &mut pose).ok()?;
        let p = pose[0];
        (p.bPoseIsValid && p.bDeviceIsConnected && p.eTrackingResult == osys::ETrackingResult::TrackingResult_Running_OK).then_some(p.mDeviceToAbsoluteTracking.m)
    }

    /// The headset's model, manufacturer and type, lower-cased and joined
    /// (for spotting headsets by name).
    pub fn hmd_identity(&self) -> String {
        [P::Prop_ModelNumber_String, P::Prop_ManufacturerName_String, P::Prop_ControllerType_String]
            .iter()
            .filter_map(|&p| self.string_prop(0, p))
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    }

    /// Headset refresh rate (Hz), if the HMD reports it.
    pub fn display_hz(&self) -> Option<f32> {
        self.float_prop(0, P::Prop_DisplayFrequency_Float).filter(|hz| *hz > 1.0)
    }

    /// Every connected device that reports battery status, in OpenVR
    /// index order (HMD is always index 0 when present). Lighthouse base
    /// stations are skipped — they're mains-powered.
    pub fn batteries(&self) -> Vec<DeviceBattery> {
        use osys::ETrackedControllerRole as R;
        use osys::ETrackedDeviceClass as C;
        let mut out = Vec::new();
        for i in 0..osys::k_unMaxTrackedDeviceCount {
            if !matches!(self.sys.is_tracked_device_connected(i), Ok(true)) {
                continue;
            }
            let kind = match self.sys.get_tracked_device_class(i) {
                Ok(C::TrackedDeviceClass_HMD) => DeviceKind::Hmd,
                Ok(C::TrackedDeviceClass_Controller) => match self.sys.get_controller_role_for_tracked_device_index(i) {
                    Ok(R::TrackedControllerRole_LeftHand) => DeviceKind::LeftHand,
                    Ok(R::TrackedControllerRole_RightHand) => DeviceKind::RightHand,
                    _ => DeviceKind::Controller,
                },
                Ok(C::TrackedDeviceClass_GenericTracker) => DeviceKind::Tracker,
                _ => continue,
            };
            let provides = self.bool_prop(i, P::Prop_DeviceProvidesBatteryStatus_Bool);
            let level = self.float_prop(i, P::Prop_DeviceBatteryPercentage_Float);
            let fraction = match (provides, level) {
                (Some(true), Some(f)) => Some(f),
                // Says nothing at all: still a device you wear, shown
                // without a level. A plain "no battery" is left out.
                (None, None) if matches!(kind, DeviceKind::Tracker | DeviceKind::Controller) => None,
                _ => continue,
            };
            out.push(DeviceBattery {
                index: i,
                kind,
                model: self.string_prop(i, P::Prop_ModelNumber_String).unwrap_or_default(),
                fraction: fraction.unwrap_or(0.0).clamp(0.0, 1.0),
                unknown: fraction.is_none(),
                charging: self.bool_prop(i, P::Prop_DeviceIsCharging_Bool).unwrap_or(false),
                icon: self.string_prop(i, P::Prop_NamedIconPathDeviceReady_String).filter(|s| !s.is_empty()),
                resource_root: self.string_prop(i, P::Prop_ResourceRoot_String).filter(|s| !s.is_empty()),
            });
        }
        out
    }

    /// Left + right hand controllers with a valid pose this frame.
    pub fn controllers(&self) -> Vec<Controller> {
        self.tracking(0.0).1
    }

    /// The headset's EDeviceActivityLevel: 0 idle, 1 in use, 2 in use
    /// (timing out), 3 standby, 4 idle (timed out); -1 unknown.
    pub fn hmd_activity(&self) -> i32 {
        // Device 0 is the headset.
        self.sys.get_tracked_device_activity_level(0).map_or(-1, |l| l.0)
    }

    /// Matrix from a tracking space (0 seated, 1 standing, 2 raw) to
    /// standing (the virtual room while RSPlayspace has its offset
    /// paused, see `room_pause`); identity for standing otherwise.
    pub fn space_to_standing(&self, space: i32) -> HmdMatrix34_t {
        let m = match space {
            0 => self.sys.get_seated_zero_pose_to_standing_absolute_tracking_pose().ok(),
            2 => self.sys.get_raw_zero_pose_to_standing_absolute_tracking_pose().ok(),
            _ => None,
        };
        let live = m.map(new).unwrap_or(HmdMatrix34_t { m: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]] });
        // Poses in that space are SteamVR's live ones: into the virtual room.
        room_pause::pose_in(live)
    }

    /// Seconds since SteamVR's last vsync (frame pacing).
    pub fn since_vsync(&self) -> Option<f32> {
        self.sys.get_time_since_last_vsync().ok().flatten().map(|(since, _frame)| since)
    }

    /// Seconds from now until this frame's photons reach the eyes (what
    /// the compositor predicts device-relative overlays to). Hit-testing
    /// with poses predicted this far means the laser clicks where its
    /// beam is drawn — on streamed headsets the gap is tens of ms.
    pub fn seconds_to_photons(&self) -> f32 {
        let hz = self.display_hz().unwrap_or(90.0);
        let to_photons = self.float_prop(0, P::Prop_SecondsFromVsyncToPhotons_Float).unwrap_or(0.0);
        let since = self.since_vsync().unwrap_or(0.0);
        (1.0 / hz - since + to_photons).clamp(0.0, 0.1)
    }

    /// HMD pose (device 0) + hand controllers, from one pose fetch.
    /// `predict`: seconds ahead (see [`System::seconds_to_photons`]).
    pub fn tracking(&self, predict: f32) -> (Option<HmdMatrix34_t>, Vec<Controller>) {
        use osys::EVRButtonId as B;
        let mut poses = [osys::TrackedDevicePose_t::default(); osys::k_unMaxTrackedDeviceCount as usize];
        let _ = self.sys.get_device_to_absolute_tracking_pose(osys::ETrackingUniverseOrigin::TrackingUniverseStanding, predict, &mut poses);
        let mut out = Vec::with_capacity(2);
        for (hand, role) in [
            (Hand::Left, osys::ETrackedControllerRole::TrackedControllerRole_LeftHand),
            (Hand::Right, osys::ETrackedControllerRole::TrackedControllerRole_RightHand),
        ] {
            let Ok(idx) = self.sys.get_tracked_device_index_for_controller_role(role) else { continue };
            let Some(pose) = poses.get(idx as usize).filter(|p| p.bPoseIsValid) else { continue };
            let Ok(Some(st)) = self.sys.get_controller_state(idx) else { continue };
            // Copy out first: VRControllerState_t is packed on Linux.
            let (pressed, axes) = (st.ulButtonPressed, st.rAxis);
            // Into the virtual room while RSPlayspace has its offset paused.
            let pose_v = room_pause::pose_in(new(pose.mDeviceToAbsoluteTracking));
            let (origin, dir) = ray_from_pose(&pose_v);
            let bit = |b: B| pressed & (1u64 << b.0) != 0;
            out.push(Controller {
                pose: pose_v,
                menu: bit(B::k_EButton_ApplicationMenu),
                grip: bit(B::k_EButton_Grip),
                index: idx,
                hand,
                origin,
                dir,
                // Analog pull where reported; fall back to the digital bit
                // (some wands report 0.0 analog with the button down).
                trigger: axes[1].x.max(if bit(B::k_EButton_SteamVR_Trigger) { 1.0 } else { 0.0 }),
                stick: [axes[0].x, axes[0].y],
            });
        }
        let hmd = poses.first().filter(|p| p.bPoseIsValid).map(|p| room_pause::pose_in(new(p.mDeviceToAbsoluteTracking)));
        (hmd, out)
    }

    /// Device index for a hand, if that controller is connected.
    pub fn hand_index(&self, hand: Hand) -> Option<u32> {
        let role = match hand {
            Hand::Left => osys::ETrackedControllerRole::TrackedControllerRole_LeftHand,
            Hand::Right => osys::ETrackedControllerRole::TrackedControllerRole_RightHand,
        };
        let i = self.sys.get_tracked_device_index_for_controller_role(role).ok()?;
        (i != osys::k_unTrackedDeviceIndexInvalid && matches!(self.sys.is_tracked_device_connected(i), Ok(true))).then_some(i)
    }

    /// Short haptic tick. `micros` is capped at 3999 by OpenVR.
    pub fn haptic(&self, index: u32, micros: u16) {
        let _ = self.sys.trigger_haptic_pulse(index, 0, micros.min(3999));
    }

    /// A controller's SteamVR type (`knuckles`, `oculus_touch`,
    /// `vive_controller`, `holographic_controller`, …): the same key the
    /// binding files are named by.
    pub fn controller_type(&self, i: u32) -> Option<String> {
        self.string_prop(i, P::Prop_ControllerType_String).filter(|s| !s.is_empty())
    }

    /// A device's model name ("Knuckles Right", …), for logs.
    pub fn model_name(&self, i: u32) -> Option<String> {
        self.string_prop(i, P::Prop_ModelNumber_String)
    }

    fn bool_prop(&self, i: u32, prop: P) -> Option<bool> {
        self.sys.get_bool_tracked_device_property(i, prop).ok()
    }

    fn float_prop(&self, i: u32, prop: P) -> Option<f32> {
        self.sys.get_float_tracked_device_property(i, prop).ok()
    }

    fn string_prop(&self, i: u32, prop: P) -> Option<String> {
        self.sys.get_string_tracked_device_property(i, prop).ok().filter(|s| !s.is_empty())
    }
}

/// One hand's SteamVR Input state for this frame.
#[derive(Copy, Clone, Debug, Default)]
pub struct HandInput {
    /// Trigger pull 0..=1.
    pub trigger: f32,
    /// Trigger click (the binding's threshold).
    pub click: bool,
    pub grab: bool,
    /// Thumbstick / trackpad (x, y).
    pub stick: [f32; 2],
    /// XSO-style click modifiers (Index trackpad S/N, Touch A·X / B·Y touch).
    pub right_mod: bool,
    pub middle_mod: bool,
    /// Dedicated right / middle click buttons (press = click at the
    /// laser, no trigger needed). Unbound by default.
    pub right_click: bool,
    pub middle_click: bool,
    /// Rising edge of the edit-mode toggle (double-press left A / X).
    pub toggle_edit: bool,
    /// The mic mute / push-to-talk action is down (level). Unbound by
    /// default: bind it in SteamVR's controller bindings.
    pub mic: bool,
    /// Rising edge of the show / hide windows action (the wrist's Windows
    /// button). Unbound by default.
    pub toggle_windows: bool,
    /// SteamVR's per-controller pointing pose (/pose/tip) — where the
    /// laser should come from. None if the binding/pose is inactive.
    pub aim: Option<HmdMatrix34_t>,
    /// SteamVR reports RSOverlay's trigger / click actions active for
    /// this hand (they go inactive when another app has the input focus).
    pub active: bool,
}

/// SteamVR Input: action manifest + per-controller default bindings,
/// rebindable by the user in SteamVR's controller-binding UI.
pub struct Input<'a> {
    input: v1::Input<'a>,
    set: osys::VRActionSetHandle_t,
    click: osys::VRActionHandle_t,
    trigger: osys::VRActionHandle_t,
    grab: osys::VRActionHandle_t,
    stick: osys::VRActionHandle_t,
    right_mod: osys::VRActionHandle_t,
    middle_mod: osys::VRActionHandle_t,
    right_click: osys::VRActionHandle_t,
    middle_click: osys::VRActionHandle_t,
    toggle_edit: osys::VRActionHandle_t,
    mic: osys::VRActionHandle_t,
    toggle_windows: osys::VRActionHandle_t,
    haptic: osys::VRActionHandle_t,
    pointer: osys::VRActionHandle_t,
    hands: [osys::VRInputValueHandle_t; 2],
}

/// What registering the app manifest did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppRegistration {
    /// First registration: auto-launch was switched on.
    pub newly_installed: bool,
    /// SteamVR will start RSOverlay with itself.
    pub auto_launch: bool,
}

impl OpenVr {
    fn applications(&self) -> Result<v1::Applications<'_>, OpenVrError> {
        self.get("IVRApplications_007")
    }

    /// Register `manifest` (absolute path to a .vrmanifest) with SteamVR
    /// permanently, so RSOverlay shows up under SteamVR's startup
    /// overlay apps. Auto-launch is switched on only the first time the
    /// app is installed; after that it's the user's choice in SteamVR
    /// (Settings → Startup / Shutdown), and we never flip it back.
    pub fn register_app(&self, manifest: &std::path::Path, app_key: &str) -> Result<AppRegistration, OpenVrError> {
        let apps = self.applications()?;
        if app_key.contains('\0') {
            return Err(OpenVrError::InvalidKey);
        }
        let was_installed = apps.is_application_installed(app_key).unwrap_or(false);
        // Re-added every start: picks up a moved exe / changed args.
        apps.add_application_manifest(&manifest.to_string_lossy(), false).map_err(OpenVrError::from_vr("AddApplicationManifest"))?;
        if !was_installed {
            apps.set_application_auto_launch(app_key, true).map_err(OpenVrError::from_vr("SetApplicationAutoLaunch"))?;
        }
        Ok(AppRegistration { newly_installed: !was_installed, auto_launch: apps.get_application_auto_launch(app_key).unwrap_or(false) })
    }

    /// The running app behind a process id: (app key, name in SteamVR).
    pub fn app_of_process(&self, pid: u32) -> Option<(String, String)> {
        let apps = self.applications().ok()?;
        let key = apps.get_application_key_by_process_id(pid).ok().filter(|k| !k.is_empty())?;
        let name = apps
            .get_application_property_string(&key, osys::EVRApplicationProperty::VRApplicationProperty_Name_String)
            .ok()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| key.clone());
        Some((key, name))
    }

    /// Drop `section` from SteamVR's `steamvr.vrsettings` (SteamVR saves
    /// the file). RSOverlay only ever passes its own app key, whose section
    /// holds the user's chosen / edited controller bindings.
    pub fn remove_settings_section(&self, section: &str) -> bool {
        self.settings().is_some_and(|s| s.remove_section(section).is_ok())
    }

    /// SteamVR's float settings, for the headset colour gain
    /// (`rsoverlay_core::headset`).
    pub fn float_settings(&self) -> Option<FloatSettings<'_>> {
        self.settings().map(|s| FloatSettings { s })
    }

    /// Watches RSPlayspace's paused-offset settings (see `room_pause`).
    pub fn room_pause_reader(&self) -> Option<room_pause::Reader<'_>> {
        self.settings().map(room_pause::Reader::new)
    }

    /// Register `manifest` (absolute path to actions.json) and resolve
    /// the RSOverlay action set.
    pub fn input(&self, manifest: &std::path::Path) -> Result<Input<'_>, OpenVrError> {
        let input: v1::Input<'_> = self.get("IVRInput_010")?;
        input.set_action_manifest_path(&manifest.to_string_lossy()).map_err(OpenVrError::from_vr("SetActionManifestPath"))?;
        let handle = |name: &str| input.get_action_handle(name).map_err(OpenVrError::from_vr("GetActionHandle"));
        let set = input.get_action_set_handle("/actions/rsoverlay").unwrap_or(0);
        let hands = ["/user/hand/left", "/user/hand/right"].map(|p| input.get_input_source_handle(p).unwrap_or(0));
        Ok(Input {
            set,
            click: handle("/actions/rsoverlay/in/Click")?,
            trigger: handle("/actions/rsoverlay/in/TriggerPull")?,
            grab: handle("/actions/rsoverlay/in/Grab")?,
            stick: handle("/actions/rsoverlay/in/Stick")?,
            right_mod: handle("/actions/rsoverlay/in/RightClickModifier")?,
            middle_mod: handle("/actions/rsoverlay/in/MiddleClickModifier")?,
            right_click: handle("/actions/rsoverlay/in/RightClick")?,
            middle_click: handle("/actions/rsoverlay/in/MiddleClick")?,
            toggle_edit: handle("/actions/rsoverlay/in/ToggleEditMode")?,
            mic: handle("/actions/rsoverlay/in/MicMute")?,
            toggle_windows: handle("/actions/rsoverlay/in/ToggleWindows")?,
            haptic: handle("/actions/rsoverlay/out/Haptic")?,
            pointer: handle("/actions/rsoverlay/in/Pointer")?,
            hands,
            input,
        })
    }
}

impl Input<'_> {
    fn digital(&self, a: osys::VRActionHandle_t, dev: osys::VRInputValueHandle_t) -> osys::InputDigitalActionData_t {
        self.input.get_digital_action_data(a, dev).unwrap_or_default()
    }

    fn analog(&self, a: osys::VRActionHandle_t, dev: osys::VRInputValueHandle_t) -> osys::InputAnalogActionData_t {
        self.input.get_analog_action_data(a, dev).unwrap_or_default()
    }

    /// Pump SteamVR Input and read both hands. [left, right].
    /// `predict`: seconds ahead, the same as the device poses.
    pub fn poll(&self, predict: f32) -> [HandInput; 2] {
        let set = osys::VRActiveActionSet_t { ulActionSet: self.set, ..Default::default() };
        let _ = self.input.update_action_state(&[set]);
        self.hands.map(|dev| {
            let on = |a| {
                let d = self.digital(a, dev);
                d.bActive && d.bState
            };
            let stick = self.analog(self.stick, dev);
            let edit = self.digital(self.toggle_edit, dev);
            let wins = self.digital(self.toggle_windows, dev);
            // Same prediction as the raw device poses, so tip-vs-grip
            // stays a constant offset (mixing clocks made the beam drift
            // while the hand moved).
            let aim = match self.input.get_pose_action_data_relative_to_now(self.pointer, osys::ETrackingUniverseOrigin::TrackingUniverseStanding, predict, dev) {
                Ok(p) => {
                    // Copy out first: the struct is packed on Linux.
                    let (active, pose) = (p.bActive, p.pose);
                    (active && pose.bPoseIsValid).then(|| room_pause::pose_in(new(pose.mDeviceToAbsoluteTracking)))
                }
                Err(_) => None,
            };
            let trigger = self.analog(self.trigger, dev);
            HandInput {
                active: trigger.bActive || self.digital(self.click, dev).bActive,
                trigger: trigger.x,
                click: on(self.click),
                grab: on(self.grab),
                stick: [stick.x, stick.y],
                right_mod: on(self.right_mod),
                middle_mod: on(self.middle_mod),
                right_click: on(self.right_click),
                middle_click: on(self.middle_click),
                toggle_edit: edit.bActive && edit.bState && edit.bChanged,
                mic: on(self.mic),
                toggle_windows: wins.bActive && wins.bState && wins.bChanged,
                aim,
            }
        })
    }

    /// Short vibration on one hand (0 = left, 1 = right).
    pub fn haptic(&self, hand: Hand, seconds: f32, amplitude: f32) {
        let dev = self.hands[if hand == Hand::Left { 0 } else { 1 }];
        let _ = self.input.trigger_haptic_vibration_action(self.haptic, 0.0, seconds, 160.0, amplitude.clamp(0.0, 1.0), dev);
    }

    /// Open SteamVR's controller bindings screen for `app_key` (in the
    /// headset, or on the desktop with `on_desktop`).
    pub fn open_binding_ui(&self, app_key: &str, on_desktop: bool) -> bool {
        // 0 = no particular action set / device.
        self.input.open_binding_ui(Some(app_key), 0, 0, on_desktop).is_ok()
    }
}

/// Device-local pose: translate `(x, y, z)` metres, then pitch about
/// the device's X axis by `pitch_deg` (negative tilts the panel's face
/// up toward the wearer). Row-major 3x4.
pub fn pose_offset_pitch(x: f32, y: f32, z: f32, pitch_deg: f32) -> HmdMatrix34_t {
    let (s, c) = pitch_deg.to_radians().sin_cos();
    HmdMatrix34_t { m: [[1.0, 0.0, 0.0, x], [0.0, c, -s, y], [0.0, s, c, z]] }
}

/// Build a row-major 3x4 pose matrix placing a point at `(x, y, z)` facing -Z.
pub fn pose_translation(x: f32, y: f32, z: f32) -> HmdMatrix34_t {
    HmdMatrix34_t { m: [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, z]] }
}

/// Read and write SteamVR float settings (`steamvr.vrsettings`).
pub struct FloatSettings<'a> {
    s: rsvr_openvr::Settings<'a>,
}

impl FloatSettings<'_> {
    /// The value in effect; unset with no SteamVR default reads as
    /// `default`. `None` when SteamVR can't say.
    pub fn get_or(&self, section: &str, key: &str, default: f32) -> Option<f32> {
        match self.s.get_float(section, key) {
            Ok(v) => v.is_finite().then_some(v),
            Err(rsvr_openvr::Error::Settings(sys::EVRSettingsError::VRSettingsError_UnsetSettingHasNoDefault)) => Some(default),
            Err(_) => None,
        }
    }

    pub fn set(&self, section: &str, key: &str, v: f32) -> bool {
        self.s.set_float(section, key, v).is_ok()
    }

    /// Drop the user's value so SteamVR's default applies again.
    pub fn remove(&self, section: &str, key: &str) -> bool {
        self.s.remove_key_in_section(section, key).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_list_is_split_and_nul_terminated() {
        assert_eq!(parse_extension_list(b"VK_KHR_a VK_KHR_b\0junk"), vec!["VK_KHR_a", "VK_KHR_b"]);
        assert!(parse_extension_list(b"\0").is_empty());
    }

    #[test]
    fn init_errors_read_as_english() {
        let e = OpenVrError::InitFailed(215).to_string();
        assert!(e.contains("215") && e.contains("wireless headset not connected"), "{e}");
    }

    #[test]
    fn pitch_tilts_normal_up() {
        // Overlay faces +Z; pitching -90° about X turns that to +Y (up).
        let m = pose_offset_pitch(0.0, 0.0, 0.0, -90.0).m;
        let normal = [m[0][2], m[1][2], m[2][2]];
        assert!(normal[0].abs() < 1e-6 && (normal[1] - 1.0).abs() < 1e-6 && normal[2].abs() < 1e-6);
    }

    #[test]
    fn ray_identity_points_down_negative_z() {
        let (o, d) = ray_from_pose(&pose_translation(1.0, 2.0, 3.0));
        assert_eq!(o, [1.0, 2.0, 3.0]);
        assert_eq!(d, [0.0, 0.0, -1.0]);
    }

    #[test]
    fn ray_follows_yaw() {
        // 90° yaw left (rotation about +Y): -Z forward becomes -X.
        let m = HmdMatrix34_t { m: [[0.0, 0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0]] };
        let (_, d) = ray_from_pose(&m);
        assert!((d[0] + 1.0).abs() < 1e-6 && d[1].abs() < 1e-6 && d[2].abs() < 1e-6);
    }
}
