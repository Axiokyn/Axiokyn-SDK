// Made by tools/wayland.py from the files of the protocols. Not to be edited
// by hand.
//
// Parts of these files, whose authors give them under the MIT licence (the
// whole of it is in THIRD-PARTY.md):
//
// wayland.xml: Copyright © 2008-2011 Kristian Høgsberg; Copyright © 2010-2011 Intel Corporation; Copyright © 2012-2013 Collabora, Ltd.
// xdg-shell.xml: Copyright © 2008-2013 Kristian Høgsberg; Copyright © 2013 Rafael Antognolli; Copyright © 2013 Jasper St. Pierre; Copyright © 2010-2013 Intel Corporation; Copyright © 2015-2017 Samsung Electronics Co., Ltd; Copyright © 2015-2017 Red Hat Inc.
// viewporter.xml: Copyright © 2013-2016 Collabora, Ltd.
// fractional-scale-v1.xml: Copyright © 2022 Kenny Levinsen
// cursor-shape-v1.xml: Copyright 2018 The Chromium Authors; Copyright 2023 Simon Ser
// color-management-v1.xml: Copyright 2019 Sebastian Wick; Copyright 2019 Erwin Burema; Copyright 2020 AMD; Copyright 2020-2024 Collabora, Ltd.; Copyright 2024 Xaver Hugl; Copyright 2022-2025 Red Hat, Inc.
// ext-background-effect-v1.xml: Copyright (C) 2015 Martin Gräßlin; Copyright (C) 2015 Marco Martin; Copyright (C) 2020 Vlad Zahorodnii; Copyright (C) 2024 Xaver Hugl
// xdg-activation-v1.xml: Copyright © 2020 Aleix Pol Gonzalez <aleixpol@kde.org>; Copyright © 2020 Carlos Garnacho <carlosg@gnome.org>
// xdg-decoration-unstable-v1.xml: Copyright © 2018 Simon Ser
// text-input-unstable-v3.xml: Copyright © 2012, 2013 Intel Corporation; Copyright © 2015, 2016 Jan Arne Petersen; Copyright © 2017, 2018 Red Hat, Inc.; Copyright © 2018 Purism SPC
// primary-selection-unstable-v1.xml: Copyright © 2015, 2016 Red Hat
// xdg-foreign-unstable-v2.xml: Copyright © 2015-2016 Red Hat Inc.
// wlr-layer-shell-unstable-v1.xml: Copyright © 2017 Drew DeVault
//! What is said to a Wayland desktop and what it says, as its protocols have it.
#![allow(dead_code, clippy::too_many_arguments)]

use super::client::{
    Arguments, Interface, Message, NONE, Object, Said, c_text, fixed, no, number, object, positive, says, text,
};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::ptr::null;

// ---- wl_registry
static WL_REGISTRY_REQUESTS: [Message; 1] =
    [Message { name: c"bind".as_ptr(), signature: c"usun".as_ptr(), types: NONE.0.as_ptr() }];
static WL_REGISTRY_EVENTS: [Message; 2] = [
    Message { name: c"global".as_ptr(), signature: c"usu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"global_remove".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_REGISTRY: Interface = Interface {
    name: c"wl_registry".as_ptr(),
    version: 1,
    method_count: 1,
    methods: &raw const WL_REGISTRY_REQUESTS as *const Message,
    event_count: 2,
    events: &raw const WL_REGISTRY_EVENTS as *const Message,
};
says!(WlRegistry, WL_REGISTRY, 1, WlRegistryEvent);
impl WlRegistry {
    pub fn bind<T: Said>(self, name: u32, version: u32) -> T {
        let of = T::INTERFACE;
        // SAFETY: its name is a text of the program.
        let called = unsafe { std::ffi::CStr::from_ptr(of.name) };
        T::from(self.0.make(0, &mut [positive(name), text(called), positive(version), no()], of, version))
    }
    /// Lets go of it: the desktop is not told.
    pub fn forget(self) {
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlRegistryEvent {
    Global { name: u32, interface: String, version: u32 },
    GlobalRemove { name: u32 },
}
impl WlRegistryEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Global { name: a.positive(0), interface: a.text(1), version: a.positive(2) },
            1 => Self::GlobalRemove { name: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wl_callback
static WL_CALLBACK_EVENTS: [Message; 1] =
    [Message { name: c"done".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static WL_CALLBACK: Interface = Interface {
    name: c"wl_callback".as_ptr(),
    version: 1,
    method_count: 0,
    methods: null(),
    event_count: 1,
    events: &raw const WL_CALLBACK_EVENTS as *const Message,
};
says!(WlCallback, WL_CALLBACK, 1, WlCallbackEvent);
impl WlCallback {
    /// Lets go of it: the desktop is not told.
    pub fn forget(self) {
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlCallbackEvent {
    Done { callback_data: u32 },
}
impl WlCallbackEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Done { callback_data: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wl_compositor
static WL_COMPOSITOR_REQUESTS: [Message; 3] = [
    Message {
        name: c"create_surface".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"create_region".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_REGION] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"release".as_ptr(), signature: c"7".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_COMPOSITOR: Interface = Interface {
    name: c"wl_compositor".as_ptr(),
    version: 7,
    method_count: 3,
    methods: &raw const WL_COMPOSITOR_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WlCompositor, WL_COMPOSITOR, 6);
impl WlCompositor {
    pub fn create_surface(self) -> WlSurface {
        WlSurface(self.0.make(0, &mut [no()], &WL_SURFACE, self.0.version()))
    }
    pub fn create_region(self) -> WlRegion {
        WlRegion(self.0.make(1, &mut [no()], &WL_REGION, self.0.version()))
    }
}
// ---- wl_shm_pool
static WL_SHM_POOL_REQUESTS: [Message; 3] = [
    Message {
        name: c"create_buffer".as_ptr(),
        signature: c"niiiiu".as_ptr(),
        types: const { &[&raw const WL_BUFFER, null(), null(), null(), null(), null()] as &[*const Interface] }
            .as_ptr(),
    },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"resize".as_ptr(), signature: c"i".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_SHM_POOL: Interface = Interface {
    name: c"wl_shm_pool".as_ptr(),
    version: 3,
    method_count: 3,
    methods: &raw const WL_SHM_POOL_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WlShmPool, WL_SHM_POOL, 1);
impl WlShmPool {
    pub fn create_buffer(self, offset: i32, width: i32, height: i32, stride: i32, format: u32) -> WlBuffer {
        WlBuffer(self.0.make(
            0,
            &mut [no(), number(offset), number(width), number(height), number(stride), positive(format)],
            &WL_BUFFER,
            self.0.version(),
        ))
    }
    pub fn destroy(self) {
        self.0.say(1, &mut []);
        self.0.end();
    }
    pub fn resize(self, size: i32) {
        self.0.say(2, &mut [number(size)]);
    }
}
// ---- wl_shm
static WL_SHM_REQUESTS: [Message; 2] = [
    Message {
        name: c"create_pool".as_ptr(),
        signature: c"nhi".as_ptr(),
        types: const { &[&raw const WL_SHM_POOL, null(), null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"release".as_ptr(), signature: c"2".as_ptr(), types: NONE.0.as_ptr() },
];
static WL_SHM_EVENTS: [Message; 1] =
    [Message { name: c"format".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static WL_SHM: Interface = Interface {
    name: c"wl_shm".as_ptr(),
    version: 3,
    method_count: 2,
    methods: &raw const WL_SHM_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const WL_SHM_EVENTS as *const Message,
};
says!(WlShm, WL_SHM, 1, WlShmEvent);
impl WlShm {
    pub fn create_pool(self, fd: BorrowedFd, size: i32) -> WlShmPool {
        WlShmPool(self.0.make(0, &mut [no(), number(fd.as_raw_fd()), number(size)], &WL_SHM_POOL, self.0.version()))
    }
}
#[derive(Debug)]
pub enum WlShmEvent {
    Format { format: u32 },
}
impl WlShmEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Format { format: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wl_buffer
static WL_BUFFER_REQUESTS: [Message; 1] =
    [Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() }];
static WL_BUFFER_EVENTS: [Message; 1] =
    [Message { name: c"release".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() }];
pub static WL_BUFFER: Interface = Interface {
    name: c"wl_buffer".as_ptr(),
    version: 1,
    method_count: 1,
    methods: &raw const WL_BUFFER_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const WL_BUFFER_EVENTS as *const Message,
};
says!(WlBuffer, WL_BUFFER, 1, WlBufferEvent);
impl WlBuffer {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlBufferEvent {
    Release,
}
impl WlBufferEvent {
    fn read(n: u32, _: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Release,
            _ => return None,
        })
    }
}
// ---- wl_data_offer
static WL_DATA_OFFER_REQUESTS: [Message; 5] = [
    Message { name: c"accept".as_ptr(), signature: c"u?s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"receive".as_ptr(), signature: c"sh".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"finish".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_actions".as_ptr(), signature: c"3uu".as_ptr(), types: NONE.0.as_ptr() },
];
static WL_DATA_OFFER_EVENTS: [Message; 3] = [
    Message { name: c"offer".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"source_actions".as_ptr(), signature: c"3u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"action".as_ptr(), signature: c"3u".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_DATA_OFFER: Interface = Interface {
    name: c"wl_data_offer".as_ptr(),
    version: 4,
    method_count: 5,
    methods: &raw const WL_DATA_OFFER_REQUESTS as *const Message,
    event_count: 3,
    events: &raw const WL_DATA_OFFER_EVENTS as *const Message,
};
says!(WlDataOffer, WL_DATA_OFFER, 3, WlDataOfferEvent);
impl WlDataOffer {
    pub fn accept(self, serial: u32, mime_type: Option<&str>) {
        let mime_type_ = mime_type.map(c_text);
        self.0.say(0, &mut [positive(serial), mime_type_.as_deref().map_or(no(), text)]);
    }
    pub fn receive(self, mime_type: &str, fd: BorrowedFd) {
        let mime_type_ = c_text(mime_type);
        self.0.say(1, &mut [text(&mime_type_), number(fd.as_raw_fd())]);
    }
    pub fn destroy(self) {
        self.0.say(2, &mut []);
        self.0.end();
    }
    pub fn finish(self) {
        self.0.say(3, &mut []);
    }
    pub fn set_actions(self, dnd_actions: u32, preferred_action: u32) {
        self.0.say(4, &mut [positive(dnd_actions), positive(preferred_action)]);
    }
}
#[derive(Debug)]
pub enum WlDataOfferEvent {
    Offer { mime_type: String },
    SourceActions { source_actions: u32 },
    Action { dnd_action: u32 },
}
impl WlDataOfferEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Offer { mime_type: a.text(0) },
            1 => Self::SourceActions { source_actions: a.positive(0) },
            2 => Self::Action { dnd_action: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wl_data_source
static WL_DATA_SOURCE_REQUESTS: [Message; 3] = [
    Message { name: c"offer".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_actions".as_ptr(), signature: c"3u".as_ptr(), types: NONE.0.as_ptr() },
];
static WL_DATA_SOURCE_EVENTS: [Message; 6] = [
    Message { name: c"target".as_ptr(), signature: c"?s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"send".as_ptr(), signature: c"sh".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"cancelled".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"dnd_drop_performed".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"dnd_finished".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"action".as_ptr(), signature: c"3u".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_DATA_SOURCE: Interface = Interface {
    name: c"wl_data_source".as_ptr(),
    version: 4,
    method_count: 3,
    methods: &raw const WL_DATA_SOURCE_REQUESTS as *const Message,
    event_count: 6,
    events: &raw const WL_DATA_SOURCE_EVENTS as *const Message,
};
says!(WlDataSource, WL_DATA_SOURCE, 3, WlDataSourceEvent);
impl WlDataSource {
    pub fn offer(self, mime_type: &str) {
        let mime_type_ = c_text(mime_type);
        self.0.say(0, &mut [text(&mime_type_)]);
    }
    pub fn destroy(self) {
        self.0.say(1, &mut []);
        self.0.end();
    }
    pub fn set_actions(self, dnd_actions: u32) {
        self.0.say(2, &mut [positive(dnd_actions)]);
    }
}
#[derive(Debug)]
pub enum WlDataSourceEvent {
    Target { mime_type: String },
    Send { mime_type: String, fd: OwnedFd },
    Cancelled,
    DndDropPerformed,
    DndFinished,
    Action { dnd_action: u32 },
}
impl WlDataSourceEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Target { mime_type: a.text(0) },
            1 => Self::Send { mime_type: a.text(0), fd: a.file(1) },
            2 => Self::Cancelled,
            3 => Self::DndDropPerformed,
            4 => Self::DndFinished,
            5 => Self::Action { dnd_action: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wl_data_device
static WL_DATA_DEVICE_REQUESTS: [Message; 3] = [
    Message {
        name: c"start_drag".as_ptr(),
        signature: c"?oo?ou".as_ptr(),
        types: const {
            &[&raw const WL_DATA_SOURCE, &raw const WL_SURFACE, &raw const WL_SURFACE, null()] as &[*const Interface]
        }
        .as_ptr(),
    },
    Message {
        name: c"set_selection".as_ptr(),
        signature: c"?ou".as_ptr(),
        types: const { &[&raw const WL_DATA_SOURCE, null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"release".as_ptr(), signature: c"2".as_ptr(), types: NONE.0.as_ptr() },
];
static WL_DATA_DEVICE_EVENTS: [Message; 6] = [
    Message {
        name: c"data_offer".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_DATA_OFFER] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"enter".as_ptr(),
        signature: c"uoff?o".as_ptr(),
        types:
            const { &[null(), &raw const WL_SURFACE, null(), null(), &raw const WL_DATA_OFFER] as &[*const Interface] }
                .as_ptr(),
    },
    Message { name: c"leave".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"motion".as_ptr(), signature: c"uff".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"drop".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"selection".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const WL_DATA_OFFER] as &[*const Interface] }.as_ptr(),
    },
];
pub static WL_DATA_DEVICE: Interface = Interface {
    name: c"wl_data_device".as_ptr(),
    version: 4,
    method_count: 3,
    methods: &raw const WL_DATA_DEVICE_REQUESTS as *const Message,
    event_count: 6,
    events: &raw const WL_DATA_DEVICE_EVENTS as *const Message,
};
says!(WlDataDevice, WL_DATA_DEVICE, 3, WlDataDeviceEvent);
impl WlDataDevice {
    pub fn start_drag(self, source: Option<WlDataSource>, origin: WlSurface, icon: Option<WlSurface>, serial: u32) {
        self.0.say(0, &mut [source.map_or(no(), object), object(origin), icon.map_or(no(), object), positive(serial)]);
    }
    pub fn set_selection(self, source: Option<WlDataSource>, serial: u32) {
        self.0.say(1, &mut [source.map_or(no(), object), positive(serial)]);
    }
    pub fn release(self) {
        if self.0.version() >= 2 {
            self.0.say(2, &mut []);
        }
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlDataDeviceEvent {
    DataOffer { id: Option<WlDataOffer> },
    Enter { serial: u32, surface: Option<WlSurface>, x: f64, y: f64, id: Option<WlDataOffer> },
    Leave,
    Motion { time: u32, x: f64, y: f64 },
    Drop,
    Selection { id: Option<WlDataOffer> },
}
impl WlDataDeviceEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::DataOffer { id: a.object(0).map(WlDataOffer) },
            1 => Self::Enter {
                serial: a.positive(0),
                surface: a.object(1).map(WlSurface),
                x: a.fixed(2),
                y: a.fixed(3),
                id: a.object(4).map(WlDataOffer),
            },
            2 => Self::Leave,
            3 => Self::Motion { time: a.positive(0), x: a.fixed(1), y: a.fixed(2) },
            4 => Self::Drop,
            5 => Self::Selection { id: a.object(0).map(WlDataOffer) },
            _ => return None,
        })
    }
}
// ---- wl_data_device_manager
static WL_DATA_DEVICE_MANAGER_REQUESTS: [Message; 3] = [
    Message {
        name: c"create_data_source".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_DATA_SOURCE] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_data_device".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const WL_DATA_DEVICE, &raw const WL_SEAT] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"release".as_ptr(), signature: c"4".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_DATA_DEVICE_MANAGER: Interface = Interface {
    name: c"wl_data_device_manager".as_ptr(),
    version: 4,
    method_count: 3,
    methods: &raw const WL_DATA_DEVICE_MANAGER_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WlDataDeviceManager, WL_DATA_DEVICE_MANAGER, 3);
impl WlDataDeviceManager {
    pub const DND_ACTION_NONE: u32 = 0;
    pub const DND_ACTION_COPY: u32 = 1;
    pub const DND_ACTION_MOVE: u32 = 2;
    pub const DND_ACTION_ASK: u32 = 4;
    pub fn create_data_source(self) -> WlDataSource {
        WlDataSource(self.0.make(0, &mut [no()], &WL_DATA_SOURCE, self.0.version()))
    }
    pub fn get_data_device(self, seat: WlSeat) -> WlDataDevice {
        WlDataDevice(self.0.make(1, &mut [no(), object(seat)], &WL_DATA_DEVICE, self.0.version()))
    }
}
// ---- wl_surface
static WL_SURFACE_REQUESTS: [Message; 12] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"attach".as_ptr(),
        signature: c"?oii".as_ptr(),
        types: const { &[&raw const WL_BUFFER, null(), null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"damage".as_ptr(), signature: c"iiii".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"frame".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_CALLBACK] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"set_opaque_region".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const WL_REGION] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"set_input_region".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const WL_REGION] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"commit".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_buffer_transform".as_ptr(), signature: c"2i".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_buffer_scale".as_ptr(), signature: c"3i".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"damage_buffer".as_ptr(), signature: c"4iiii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"offset".as_ptr(), signature: c"5ii".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_release".as_ptr(),
        signature: c"7n".as_ptr(),
        types: const { &[&raw const WL_CALLBACK] as &[*const Interface] }.as_ptr(),
    },
];
static WL_SURFACE_EVENTS: [Message; 4] = [
    Message {
        name: c"enter".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_OUTPUT] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"leave".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_OUTPUT] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"preferred_buffer_scale".as_ptr(), signature: c"6i".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"preferred_buffer_transform".as_ptr(), signature: c"6u".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_SURFACE: Interface = Interface {
    name: c"wl_surface".as_ptr(),
    version: 7,
    method_count: 12,
    methods: &raw const WL_SURFACE_REQUESTS as *const Message,
    event_count: 4,
    events: &raw const WL_SURFACE_EVENTS as *const Message,
};
says!(WlSurface, WL_SURFACE, 6, WlSurfaceEvent);
impl WlSurface {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn attach(self, buffer: Option<WlBuffer>, x: i32, y: i32) {
        self.0.say(1, &mut [buffer.map_or(no(), object), number(x), number(y)]);
    }
    pub fn damage(self, x: i32, y: i32, width: i32, height: i32) {
        self.0.say(2, &mut [number(x), number(y), number(width), number(height)]);
    }
    pub fn frame(self) -> WlCallback {
        WlCallback(self.0.make(3, &mut [no()], &WL_CALLBACK, self.0.version()))
    }
    pub fn set_opaque_region(self, region: Option<WlRegion>) {
        self.0.say(4, &mut [region.map_or(no(), object)]);
    }
    pub fn set_input_region(self, region: Option<WlRegion>) {
        self.0.say(5, &mut [region.map_or(no(), object)]);
    }
    pub fn commit(self) {
        self.0.say(6, &mut []);
    }
    pub fn set_buffer_transform(self, transform: i32) {
        self.0.say(7, &mut [number(transform)]);
    }
    pub fn set_buffer_scale(self, scale: i32) {
        self.0.say(8, &mut [number(scale)]);
    }
    pub fn damage_buffer(self, x: i32, y: i32, width: i32, height: i32) {
        self.0.say(9, &mut [number(x), number(y), number(width), number(height)]);
    }
    pub fn offset(self, x: i32, y: i32) {
        self.0.say(10, &mut [number(x), number(y)]);
    }
}
#[derive(Debug)]
pub enum WlSurfaceEvent {
    Enter { output: Option<WlOutput> },
    Leave { output: Option<WlOutput> },
    PreferredBufferScale { factor: i32 },
    PreferredBufferTransform { transform: u32 },
}
impl WlSurfaceEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Enter { output: a.object(0).map(WlOutput) },
            1 => Self::Leave { output: a.object(0).map(WlOutput) },
            2 => Self::PreferredBufferScale { factor: a.number(0) },
            3 => Self::PreferredBufferTransform { transform: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wl_seat
static WL_SEAT_REQUESTS: [Message; 4] = [
    Message {
        name: c"get_pointer".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_POINTER] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_keyboard".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_KEYBOARD] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_touch".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const WL_TOUCH] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"release".as_ptr(), signature: c"5".as_ptr(), types: NONE.0.as_ptr() },
];
static WL_SEAT_EVENTS: [Message; 2] = [
    Message { name: c"capabilities".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"name".as_ptr(), signature: c"2s".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_SEAT: Interface = Interface {
    name: c"wl_seat".as_ptr(),
    version: 11,
    method_count: 4,
    methods: &raw const WL_SEAT_REQUESTS as *const Message,
    event_count: 2,
    events: &raw const WL_SEAT_EVENTS as *const Message,
};
says!(WlSeat, WL_SEAT, 8, WlSeatEvent);
impl WlSeat {
    pub const CAPABILITY_POINTER: u32 = 1;
    pub const CAPABILITY_KEYBOARD: u32 = 2;
    pub const CAPABILITY_TOUCH: u32 = 4;
    pub fn get_pointer(self) -> WlPointer {
        WlPointer(self.0.make(0, &mut [no()], &WL_POINTER, self.0.version()))
    }
    pub fn get_keyboard(self) -> WlKeyboard {
        WlKeyboard(self.0.make(1, &mut [no()], &WL_KEYBOARD, self.0.version()))
    }
    pub fn get_touch(self) -> WlTouch {
        WlTouch(self.0.make(2, &mut [no()], &WL_TOUCH, self.0.version()))
    }
    pub fn release(self) {
        if self.0.version() >= 5 {
            self.0.say(3, &mut []);
        }
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlSeatEvent {
    Capabilities { capabilities: u32 },
    Name { name: String },
}
impl WlSeatEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Capabilities { capabilities: a.positive(0) },
            1 => Self::Name { name: a.text(0) },
            _ => return None,
        })
    }
}
// ---- wl_pointer
static WL_POINTER_REQUESTS: [Message; 2] = [
    Message {
        name: c"set_cursor".as_ptr(),
        signature: c"u?oii".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE, null(), null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"release".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() },
];
static WL_POINTER_EVENTS: [Message; 12] = [
    Message {
        name: c"enter".as_ptr(),
        signature: c"uoff".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE, null(), null()] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"leave".as_ptr(),
        signature: c"uo".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"motion".as_ptr(), signature: c"uff".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"button".as_ptr(), signature: c"uuuu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"axis".as_ptr(), signature: c"uuf".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"frame".as_ptr(), signature: c"5".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"axis_source".as_ptr(), signature: c"5u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"axis_stop".as_ptr(), signature: c"5uu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"axis_discrete".as_ptr(), signature: c"5ui".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"axis_value120".as_ptr(), signature: c"8ui".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"axis_relative_direction".as_ptr(), signature: c"9uu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"warp".as_ptr(), signature: c"11ff".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_POINTER: Interface = Interface {
    name: c"wl_pointer".as_ptr(),
    version: 11,
    method_count: 2,
    methods: &raw const WL_POINTER_REQUESTS as *const Message,
    event_count: 12,
    events: &raw const WL_POINTER_EVENTS as *const Message,
};
says!(WlPointer, WL_POINTER, 8, WlPointerEvent);
impl WlPointer {
    pub const BUTTON_STATE_RELEASED: u32 = 0;
    pub const BUTTON_STATE_PRESSED: u32 = 1;
    pub const AXIS_VERTICAL_SCROLL: u32 = 0;
    pub const AXIS_HORIZONTAL_SCROLL: u32 = 1;
    pub const AXIS_SOURCE_WHEEL: u32 = 0;
    pub const AXIS_SOURCE_FINGER: u32 = 1;
    pub const AXIS_SOURCE_CONTINUOUS: u32 = 2;
    pub const AXIS_SOURCE_WHEEL_TILT: u32 = 3;
    pub const AXIS_RELATIVE_DIRECTION_IDENTICAL: u32 = 0;
    pub const AXIS_RELATIVE_DIRECTION_INVERTED: u32 = 1;
    pub fn set_cursor(self, serial: u32, surface: Option<WlSurface>, hotspot_x: i32, hotspot_y: i32) {
        self.0.say(0, &mut [positive(serial), surface.map_or(no(), object), number(hotspot_x), number(hotspot_y)]);
    }
    pub fn release(self) {
        if self.0.version() >= 3 {
            self.0.say(1, &mut []);
        }
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlPointerEvent {
    Enter { serial: u32, surface: Option<WlSurface>, surface_x: f64, surface_y: f64 },
    Leave { serial: u32, surface: Option<WlSurface> },
    Motion { time: u32, surface_x: f64, surface_y: f64 },
    Button { serial: u32, time: u32, button: u32, state: u32 },
    Axis { time: u32, axis: u32, value: f64 },
    Frame,
    AxisSource { axis_source: u32 },
    AxisStop { time: u32, axis: u32 },
    AxisDiscrete { axis: u32, discrete: i32 },
    AxisValue120 { axis: u32, value120: i32 },
}
impl WlPointerEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Enter {
                serial: a.positive(0),
                surface: a.object(1).map(WlSurface),
                surface_x: a.fixed(2),
                surface_y: a.fixed(3),
            },
            1 => Self::Leave { serial: a.positive(0), surface: a.object(1).map(WlSurface) },
            2 => Self::Motion { time: a.positive(0), surface_x: a.fixed(1), surface_y: a.fixed(2) },
            3 => {
                Self::Button { serial: a.positive(0), time: a.positive(1), button: a.positive(2), state: a.positive(3) }
            }
            4 => Self::Axis { time: a.positive(0), axis: a.positive(1), value: a.fixed(2) },
            5 => Self::Frame,
            6 => Self::AxisSource { axis_source: a.positive(0) },
            7 => Self::AxisStop { time: a.positive(0), axis: a.positive(1) },
            8 => Self::AxisDiscrete { axis: a.positive(0), discrete: a.number(1) },
            9 => Self::AxisValue120 { axis: a.positive(0), value120: a.number(1) },
            _ => return None,
        })
    }
}
// ---- wl_keyboard
static WL_KEYBOARD_REQUESTS: [Message; 1] =
    [Message { name: c"release".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() }];
static WL_KEYBOARD_EVENTS: [Message; 6] = [
    Message { name: c"keymap".as_ptr(), signature: c"uhu".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"enter".as_ptr(),
        signature: c"uoa".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE, null()] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"leave".as_ptr(),
        signature: c"uo".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"key".as_ptr(), signature: c"uuuu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"modifiers".as_ptr(), signature: c"uuuuu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"repeat_info".as_ptr(), signature: c"4ii".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_KEYBOARD: Interface = Interface {
    name: c"wl_keyboard".as_ptr(),
    version: 11,
    method_count: 1,
    methods: &raw const WL_KEYBOARD_REQUESTS as *const Message,
    event_count: 6,
    events: &raw const WL_KEYBOARD_EVENTS as *const Message,
};
says!(WlKeyboard, WL_KEYBOARD, 8, WlKeyboardEvent);
impl WlKeyboard {
    pub const KEYMAP_FORMAT_NO_KEYMAP: u32 = 0;
    pub const KEYMAP_FORMAT_XKB_V1: u32 = 1;
    pub const KEY_STATE_RELEASED: u32 = 0;
    pub const KEY_STATE_PRESSED: u32 = 1;
    pub const KEY_STATE_REPEATED: u32 = 2;
    pub fn release(self) {
        if self.0.version() >= 3 {
            self.0.say(0, &mut []);
        }
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlKeyboardEvent {
    Keymap { format: u32, fd: OwnedFd, size: u32 },
    Enter { serial: u32, surface: Option<WlSurface>, keys: Vec<u8> },
    Leave { serial: u32, surface: Option<WlSurface> },
    Key { serial: u32, time: u32, key: u32, state: u32 },
    Modifiers { serial: u32, mods_depressed: u32, mods_latched: u32, mods_locked: u32, group: u32 },
    RepeatInfo { rate: i32, delay: i32 },
}
impl WlKeyboardEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Keymap { format: a.positive(0), fd: a.file(1), size: a.positive(2) },
            1 => Self::Enter { serial: a.positive(0), surface: a.object(1).map(WlSurface), keys: a.array(2) },
            2 => Self::Leave { serial: a.positive(0), surface: a.object(1).map(WlSurface) },
            3 => Self::Key { serial: a.positive(0), time: a.positive(1), key: a.positive(2), state: a.positive(3) },
            4 => Self::Modifiers {
                serial: a.positive(0),
                mods_depressed: a.positive(1),
                mods_latched: a.positive(2),
                mods_locked: a.positive(3),
                group: a.positive(4),
            },
            5 => Self::RepeatInfo { rate: a.number(0), delay: a.number(1) },
            _ => return None,
        })
    }
}
// ---- wl_touch
static WL_TOUCH_REQUESTS: [Message; 1] =
    [Message { name: c"release".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() }];
static WL_TOUCH_EVENTS: [Message; 7] = [
    Message {
        name: c"down".as_ptr(),
        signature: c"uuoiff".as_ptr(),
        types: const { &[null(), null(), &raw const WL_SURFACE, null(), null(), null()] as &[*const Interface] }
            .as_ptr(),
    },
    Message { name: c"up".as_ptr(), signature: c"uui".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"motion".as_ptr(), signature: c"uiff".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"frame".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"cancel".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"shape".as_ptr(), signature: c"6iff".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"orientation".as_ptr(), signature: c"6if".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_TOUCH: Interface = Interface {
    name: c"wl_touch".as_ptr(),
    version: 11,
    method_count: 1,
    methods: &raw const WL_TOUCH_REQUESTS as *const Message,
    event_count: 7,
    events: &raw const WL_TOUCH_EVENTS as *const Message,
};
says!(WlTouch, WL_TOUCH, 8, WlTouchEvent);
impl WlTouch {
    pub fn release(self) {
        if self.0.version() >= 3 {
            self.0.say(0, &mut []);
        }
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlTouchEvent {
    Down { serial: u32, time: u32, surface: Option<WlSurface>, id: i32, x: f64, y: f64 },
    Up { serial: u32, time: u32, id: i32 },
    Motion { time: u32, id: i32, x: f64, y: f64 },
    Frame,
    Cancel,
    Shape { id: i32, major: f64, minor: f64 },
    Orientation { id: i32, orientation: f64 },
}
impl WlTouchEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Down {
                serial: a.positive(0),
                time: a.positive(1),
                surface: a.object(2).map(WlSurface),
                id: a.number(3),
                x: a.fixed(4),
                y: a.fixed(5),
            },
            1 => Self::Up { serial: a.positive(0), time: a.positive(1), id: a.number(2) },
            2 => Self::Motion { time: a.positive(0), id: a.number(1), x: a.fixed(2), y: a.fixed(3) },
            3 => Self::Frame,
            4 => Self::Cancel,
            5 => Self::Shape { id: a.number(0), major: a.fixed(1), minor: a.fixed(2) },
            6 => Self::Orientation { id: a.number(0), orientation: a.fixed(1) },
            _ => return None,
        })
    }
}
// ---- wl_output
static WL_OUTPUT_REQUESTS: [Message; 1] =
    [Message { name: c"release".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() }];
static WL_OUTPUT_EVENTS: [Message; 6] = [
    Message { name: c"geometry".as_ptr(), signature: c"iiiiissi".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"mode".as_ptr(), signature: c"uiii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"done".as_ptr(), signature: c"2".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"scale".as_ptr(), signature: c"2i".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"name".as_ptr(), signature: c"4s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"description".as_ptr(), signature: c"4s".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_OUTPUT: Interface = Interface {
    name: c"wl_output".as_ptr(),
    version: 4,
    method_count: 1,
    methods: &raw const WL_OUTPUT_REQUESTS as *const Message,
    event_count: 6,
    events: &raw const WL_OUTPUT_EVENTS as *const Message,
};
says!(WlOutput, WL_OUTPUT, 4, WlOutputEvent);
impl WlOutput {
    pub const TRANSFORM_NORMAL: u32 = 0;
    pub const TRANSFORM_90: u32 = 1;
    pub const TRANSFORM_180: u32 = 2;
    pub const TRANSFORM_270: u32 = 3;
    pub const TRANSFORM_FLIPPED: u32 = 4;
    pub const TRANSFORM_FLIPPED_90: u32 = 5;
    pub const TRANSFORM_FLIPPED_180: u32 = 6;
    pub const TRANSFORM_FLIPPED_270: u32 = 7;
    pub const MODE_CURRENT: u32 = 0x1;
    pub const MODE_PREFERRED: u32 = 0x2;
    pub fn release(self) {
        if self.0.version() >= 3 {
            self.0.say(0, &mut []);
        }
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WlOutputEvent {
    Geometry {
        x: i32,
        y: i32,
        physical_width: i32,
        physical_height: i32,
        subpixel: i32,
        make: String,
        model: String,
        transform: i32,
    },
    Mode {
        flags: u32,
        width: i32,
        height: i32,
        refresh: i32,
    },
    Done,
    Scale {
        factor: i32,
    },
    Name {
        name: String,
    },
    Description {
        description: String,
    },
}
impl WlOutputEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Geometry {
                x: a.number(0),
                y: a.number(1),
                physical_width: a.number(2),
                physical_height: a.number(3),
                subpixel: a.number(4),
                make: a.text(5),
                model: a.text(6),
                transform: a.number(7),
            },
            1 => Self::Mode { flags: a.positive(0), width: a.number(1), height: a.number(2), refresh: a.number(3) },
            2 => Self::Done,
            3 => Self::Scale { factor: a.number(0) },
            4 => Self::Name { name: a.text(0) },
            5 => Self::Description { description: a.text(0) },
            _ => return None,
        })
    }
}
// ---- wl_region
static WL_REGION_REQUESTS: [Message; 3] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"add".as_ptr(), signature: c"iiii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"subtract".as_ptr(), signature: c"iiii".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_REGION: Interface = Interface {
    name: c"wl_region".as_ptr(),
    version: 7,
    method_count: 3,
    methods: &raw const WL_REGION_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WlRegion, WL_REGION, 1);
impl WlRegion {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn add(self, x: i32, y: i32, width: i32, height: i32) {
        self.0.say(1, &mut [number(x), number(y), number(width), number(height)]);
    }
    pub fn subtract(self, x: i32, y: i32, width: i32, height: i32) {
        self.0.say(2, &mut [number(x), number(y), number(width), number(height)]);
    }
}
// ---- wl_subcompositor
static WL_SUBCOMPOSITOR_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_subsurface".as_ptr(),
        signature: c"noo".as_ptr(),
        types:
            const { &[&raw const WL_SUBSURFACE, &raw const WL_SURFACE, &raw const WL_SURFACE] as &[*const Interface] }
                .as_ptr(),
    },
];
pub static WL_SUBCOMPOSITOR: Interface = Interface {
    name: c"wl_subcompositor".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const WL_SUBCOMPOSITOR_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WlSubcompositor, WL_SUBCOMPOSITOR, 1);
impl WlSubcompositor {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_subsurface(self, surface: WlSurface, parent: WlSurface) -> WlSubsurface {
        WlSubsurface(self.0.make(1, &mut [no(), object(surface), object(parent)], &WL_SUBSURFACE, self.0.version()))
    }
}
// ---- wl_subsurface
static WL_SUBSURFACE_REQUESTS: [Message; 6] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_position".as_ptr(), signature: c"ii".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"place_above".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"place_below".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"set_sync".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_desync".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WL_SUBSURFACE: Interface = Interface {
    name: c"wl_subsurface".as_ptr(),
    version: 1,
    method_count: 6,
    methods: &raw const WL_SUBSURFACE_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WlSubsurface, WL_SUBSURFACE, 1);
impl WlSubsurface {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn set_position(self, x: i32, y: i32) {
        self.0.say(1, &mut [number(x), number(y)]);
    }
    pub fn place_above(self, sibling: WlSurface) {
        self.0.say(2, &mut [object(sibling)]);
    }
    pub fn place_below(self, sibling: WlSurface) {
        self.0.say(3, &mut [object(sibling)]);
    }
    pub fn set_sync(self) {
        self.0.say(4, &mut []);
    }
    pub fn set_desync(self) {
        self.0.say(5, &mut []);
    }
}
// ---- xdg_wm_base
static XDG_WM_BASE_REQUESTS: [Message; 4] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"create_positioner".as_ptr(), signature: c"n".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_xdg_surface".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const XDG_SURFACE, &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"pong".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
];
static XDG_WM_BASE_EVENTS: [Message; 1] =
    [Message { name: c"ping".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static XDG_WM_BASE: Interface = Interface {
    name: c"xdg_wm_base".as_ptr(),
    version: 7,
    method_count: 4,
    methods: &raw const XDG_WM_BASE_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const XDG_WM_BASE_EVENTS as *const Message,
};
says!(XdgWmBase, XDG_WM_BASE, 6, XdgWmBaseEvent);
impl XdgWmBase {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_xdg_surface(self, surface: WlSurface) -> XdgSurface {
        XdgSurface(self.0.make(2, &mut [no(), object(surface)], &XDG_SURFACE, self.0.version()))
    }
    pub fn pong(self, serial: u32) {
        self.0.say(3, &mut [positive(serial)]);
    }
}
#[derive(Debug)]
pub enum XdgWmBaseEvent {
    Ping { serial: u32 },
}
impl XdgWmBaseEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Ping { serial: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- xdg_surface
static XDG_SURFACE_REQUESTS: [Message; 5] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_toplevel".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const XDG_TOPLEVEL] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_popup".as_ptr(),
        signature: c"n?oo".as_ptr(),
        types: const { &[null(), &raw const XDG_SURFACE, null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"set_window_geometry".as_ptr(), signature: c"iiii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"ack_configure".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
];
static XDG_SURFACE_EVENTS: [Message; 1] =
    [Message { name: c"configure".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static XDG_SURFACE: Interface = Interface {
    name: c"xdg_surface".as_ptr(),
    version: 7,
    method_count: 5,
    methods: &raw const XDG_SURFACE_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const XDG_SURFACE_EVENTS as *const Message,
};
says!(XdgSurface, XDG_SURFACE, 6, XdgSurfaceEvent);
impl XdgSurface {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_toplevel(self) -> XdgToplevel {
        XdgToplevel(self.0.make(1, &mut [no()], &XDG_TOPLEVEL, self.0.version()))
    }
    pub fn set_window_geometry(self, x: i32, y: i32, width: i32, height: i32) {
        self.0.say(3, &mut [number(x), number(y), number(width), number(height)]);
    }
    pub fn ack_configure(self, serial: u32) {
        self.0.say(4, &mut [positive(serial)]);
    }
}
#[derive(Debug)]
pub enum XdgSurfaceEvent {
    Configure { serial: u32 },
}
impl XdgSurfaceEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Configure { serial: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- xdg_toplevel
static XDG_TOPLEVEL_REQUESTS: [Message; 14] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"set_parent".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const XDG_TOPLEVEL] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"set_title".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_app_id".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"show_window_menu".as_ptr(),
        signature: c"ouii".as_ptr(),
        types: const { &[&raw const WL_SEAT, null(), null(), null()] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"move".as_ptr(),
        signature: c"ou".as_ptr(),
        types: const { &[&raw const WL_SEAT, null()] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"resize".as_ptr(),
        signature: c"ouu".as_ptr(),
        types: const { &[&raw const WL_SEAT, null(), null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"set_max_size".as_ptr(), signature: c"ii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_min_size".as_ptr(), signature: c"ii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_maximized".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"unset_maximized".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"set_fullscreen".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const WL_OUTPUT] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"unset_fullscreen".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_minimized".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
static XDG_TOPLEVEL_EVENTS: [Message; 4] = [
    Message { name: c"configure".as_ptr(), signature: c"iia".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"close".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"configure_bounds".as_ptr(), signature: c"4ii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"wm_capabilities".as_ptr(), signature: c"5a".as_ptr(), types: NONE.0.as_ptr() },
];
pub static XDG_TOPLEVEL: Interface = Interface {
    name: c"xdg_toplevel".as_ptr(),
    version: 7,
    method_count: 14,
    methods: &raw const XDG_TOPLEVEL_REQUESTS as *const Message,
    event_count: 4,
    events: &raw const XDG_TOPLEVEL_EVENTS as *const Message,
};
says!(XdgToplevel, XDG_TOPLEVEL, 6, XdgToplevelEvent);
impl XdgToplevel {
    pub const RESIZE_EDGE_NONE: u32 = 0;
    pub const RESIZE_EDGE_TOP: u32 = 1;
    pub const RESIZE_EDGE_BOTTOM: u32 = 2;
    pub const RESIZE_EDGE_LEFT: u32 = 4;
    pub const RESIZE_EDGE_TOP_LEFT: u32 = 5;
    pub const RESIZE_EDGE_BOTTOM_LEFT: u32 = 6;
    pub const RESIZE_EDGE_RIGHT: u32 = 8;
    pub const RESIZE_EDGE_TOP_RIGHT: u32 = 9;
    pub const RESIZE_EDGE_BOTTOM_RIGHT: u32 = 10;
    pub const STATE_MAXIMIZED: u32 = 1;
    pub const STATE_FULLSCREEN: u32 = 2;
    pub const STATE_RESIZING: u32 = 3;
    pub const STATE_ACTIVATED: u32 = 4;
    pub const STATE_TILED_LEFT: u32 = 5;
    pub const STATE_TILED_RIGHT: u32 = 6;
    pub const STATE_TILED_TOP: u32 = 7;
    pub const STATE_TILED_BOTTOM: u32 = 8;
    pub const STATE_SUSPENDED: u32 = 9;
    pub const STATE_CONSTRAINED_LEFT: u32 = 10;
    pub const STATE_CONSTRAINED_RIGHT: u32 = 11;
    pub const STATE_CONSTRAINED_TOP: u32 = 12;
    pub const STATE_CONSTRAINED_BOTTOM: u32 = 13;
    pub const WM_CAPABILITIES_WINDOW_MENU: u32 = 1;
    pub const WM_CAPABILITIES_MAXIMIZE: u32 = 2;
    pub const WM_CAPABILITIES_FULLSCREEN: u32 = 3;
    pub const WM_CAPABILITIES_MINIMIZE: u32 = 4;
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn set_parent(self, parent: Option<XdgToplevel>) {
        self.0.say(1, &mut [parent.map_or(no(), object)]);
    }
    pub fn set_title(self, title: &str) {
        let title_ = c_text(title);
        self.0.say(2, &mut [text(&title_)]);
    }
    pub fn set_app_id(self, app_id: &str) {
        let app_id_ = c_text(app_id);
        self.0.say(3, &mut [text(&app_id_)]);
    }
    pub fn show_window_menu(self, seat: WlSeat, serial: u32, x: i32, y: i32) {
        self.0.say(4, &mut [object(seat), positive(serial), number(x), number(y)]);
    }
    pub fn drag(self, seat: WlSeat, serial: u32) {
        self.0.say(5, &mut [object(seat), positive(serial)]);
    }
    pub fn resize(self, seat: WlSeat, serial: u32, edges: u32) {
        self.0.say(6, &mut [object(seat), positive(serial), positive(edges)]);
    }
    pub fn set_max_size(self, width: i32, height: i32) {
        self.0.say(7, &mut [number(width), number(height)]);
    }
    pub fn set_min_size(self, width: i32, height: i32) {
        self.0.say(8, &mut [number(width), number(height)]);
    }
    pub fn set_maximized(self) {
        self.0.say(9, &mut []);
    }
    pub fn unset_maximized(self) {
        self.0.say(10, &mut []);
    }
    pub fn set_fullscreen(self, output: Option<WlOutput>) {
        self.0.say(11, &mut [output.map_or(no(), object)]);
    }
    pub fn unset_fullscreen(self) {
        self.0.say(12, &mut []);
    }
    pub fn set_minimized(self) {
        self.0.say(13, &mut []);
    }
}
#[derive(Debug)]
pub enum XdgToplevelEvent {
    Configure { width: i32, height: i32, states: Vec<u8> },
    Close,
    ConfigureBounds { width: i32, height: i32 },
    WmCapabilities { capabilities: Vec<u8> },
}
impl XdgToplevelEvent {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Configure { width: a.number(0), height: a.number(1), states: a.array(2) },
            1 => Self::Close,
            2 => Self::ConfigureBounds { width: a.number(0), height: a.number(1) },
            3 => Self::WmCapabilities { capabilities: a.array(0) },
            _ => return None,
        })
    }
}
// ---- wp_viewporter
static WP_VIEWPORTER_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_viewport".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const WP_VIEWPORT, &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
];
pub static WP_VIEWPORTER: Interface = Interface {
    name: c"wp_viewporter".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const WP_VIEWPORTER_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WpViewporter, WP_VIEWPORTER, 1);
impl WpViewporter {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_viewport(self, surface: WlSurface) -> WpViewport {
        WpViewport(self.0.make(1, &mut [no(), object(surface)], &WP_VIEWPORT, self.0.version()))
    }
}
// ---- wp_viewport
static WP_VIEWPORT_REQUESTS: [Message; 3] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_source".as_ptr(), signature: c"ffff".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_destination".as_ptr(), signature: c"ii".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WP_VIEWPORT: Interface = Interface {
    name: c"wp_viewport".as_ptr(),
    version: 1,
    method_count: 3,
    methods: &raw const WP_VIEWPORT_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WpViewport, WP_VIEWPORT, 1);
impl WpViewport {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn set_source(self, x: f64, y: f64, width: f64, height: f64) {
        self.0.say(1, &mut [fixed(x), fixed(y), fixed(width), fixed(height)]);
    }
    pub fn set_destination(self, width: i32, height: i32) {
        self.0.say(2, &mut [number(width), number(height)]);
    }
}
// ---- wp_fractional_scale_manager_v1
static WP_FRACTIONAL_SCALE_MANAGER_V1_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_fractional_scale".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const WP_FRACTIONAL_SCALE_V1, &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
];
pub static WP_FRACTIONAL_SCALE_MANAGER_V1: Interface = Interface {
    name: c"wp_fractional_scale_manager_v1".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const WP_FRACTIONAL_SCALE_MANAGER_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WpFractionalScaleManagerV1, WP_FRACTIONAL_SCALE_MANAGER_V1, 1);
impl WpFractionalScaleManagerV1 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_fractional_scale(self, surface: WlSurface) -> WpFractionalScaleV1 {
        WpFractionalScaleV1(self.0.make(1, &mut [no(), object(surface)], &WP_FRACTIONAL_SCALE_V1, self.0.version()))
    }
}
// ---- wp_fractional_scale_v1
static WP_FRACTIONAL_SCALE_V1_REQUESTS: [Message; 1] =
    [Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() }];
static WP_FRACTIONAL_SCALE_V1_EVENTS: [Message; 1] =
    [Message { name: c"preferred_scale".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static WP_FRACTIONAL_SCALE_V1: Interface = Interface {
    name: c"wp_fractional_scale_v1".as_ptr(),
    version: 1,
    method_count: 1,
    methods: &raw const WP_FRACTIONAL_SCALE_V1_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const WP_FRACTIONAL_SCALE_V1_EVENTS as *const Message,
};
says!(WpFractionalScaleV1, WP_FRACTIONAL_SCALE_V1, 1, WpFractionalScaleV1Event);
impl WpFractionalScaleV1 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WpFractionalScaleV1Event {
    PreferredScale { scale: u32 },
}
impl WpFractionalScaleV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::PreferredScale { scale: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- wp_cursor_shape_manager_v1
static WP_CURSOR_SHAPE_MANAGER_V1_REQUESTS: [Message; 3] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_pointer".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const WP_CURSOR_SHAPE_DEVICE_V1, &raw const WL_POINTER] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_tablet_tool_v2".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const WP_CURSOR_SHAPE_DEVICE_V1, null()] as &[*const Interface] }.as_ptr(),
    },
];
pub static WP_CURSOR_SHAPE_MANAGER_V1: Interface = Interface {
    name: c"wp_cursor_shape_manager_v1".as_ptr(),
    version: 2,
    method_count: 3,
    methods: &raw const WP_CURSOR_SHAPE_MANAGER_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WpCursorShapeManagerV1, WP_CURSOR_SHAPE_MANAGER_V1, 1);
impl WpCursorShapeManagerV1 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_pointer(self, pointer: WlPointer) -> WpCursorShapeDeviceV1 {
        WpCursorShapeDeviceV1(self.0.make(
            1,
            &mut [no(), object(pointer)],
            &WP_CURSOR_SHAPE_DEVICE_V1,
            self.0.version(),
        ))
    }
}
// ---- wp_cursor_shape_device_v1
static WP_CURSOR_SHAPE_DEVICE_V1_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_shape".as_ptr(), signature: c"uu".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WP_CURSOR_SHAPE_DEVICE_V1: Interface = Interface {
    name: c"wp_cursor_shape_device_v1".as_ptr(),
    version: 2,
    method_count: 2,
    methods: &raw const WP_CURSOR_SHAPE_DEVICE_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(WpCursorShapeDeviceV1, WP_CURSOR_SHAPE_DEVICE_V1, 1);
impl WpCursorShapeDeviceV1 {
    pub const SHAPE_DEFAULT: u32 = 1;
    pub const SHAPE_CONTEXT_MENU: u32 = 2;
    pub const SHAPE_HELP: u32 = 3;
    pub const SHAPE_POINTER: u32 = 4;
    pub const SHAPE_PROGRESS: u32 = 5;
    pub const SHAPE_WAIT: u32 = 6;
    pub const SHAPE_CELL: u32 = 7;
    pub const SHAPE_CROSSHAIR: u32 = 8;
    pub const SHAPE_TEXT: u32 = 9;
    pub const SHAPE_VERTICAL_TEXT: u32 = 10;
    pub const SHAPE_ALIAS: u32 = 11;
    pub const SHAPE_COPY: u32 = 12;
    pub const SHAPE_MOVE: u32 = 13;
    pub const SHAPE_NO_DROP: u32 = 14;
    pub const SHAPE_NOT_ALLOWED: u32 = 15;
    pub const SHAPE_GRAB: u32 = 16;
    pub const SHAPE_GRABBING: u32 = 17;
    pub const SHAPE_E_RESIZE: u32 = 18;
    pub const SHAPE_N_RESIZE: u32 = 19;
    pub const SHAPE_NE_RESIZE: u32 = 20;
    pub const SHAPE_NW_RESIZE: u32 = 21;
    pub const SHAPE_S_RESIZE: u32 = 22;
    pub const SHAPE_SE_RESIZE: u32 = 23;
    pub const SHAPE_SW_RESIZE: u32 = 24;
    pub const SHAPE_W_RESIZE: u32 = 25;
    pub const SHAPE_EW_RESIZE: u32 = 26;
    pub const SHAPE_NS_RESIZE: u32 = 27;
    pub const SHAPE_NESW_RESIZE: u32 = 28;
    pub const SHAPE_NWSE_RESIZE: u32 = 29;
    pub const SHAPE_COL_RESIZE: u32 = 30;
    pub const SHAPE_ROW_RESIZE: u32 = 31;
    pub const SHAPE_ALL_SCROLL: u32 = 32;
    pub const SHAPE_ZOOM_IN: u32 = 33;
    pub const SHAPE_ZOOM_OUT: u32 = 34;
    pub const SHAPE_DND_ASK: u32 = 35;
    pub const SHAPE_ALL_RESIZE: u32 = 36;
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn set_shape(self, serial: u32, shape: u32) {
        self.0.say(1, &mut [positive(serial), positive(shape)]);
    }
}
// ---- wp_color_manager_v1
static WP_COLOR_MANAGER_V1_REQUESTS: [Message; 9] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_output".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[null(), &raw const WL_OUTPUT] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_surface".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_surface_feedback".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"create_icc_creator".as_ptr(), signature: c"n".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"create_parametric_creator".as_ptr(), signature: c"n".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"create_windows_scrgb".as_ptr(), signature: c"n".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"get_image_description".as_ptr(), signature: c"2no".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"create_windows_bt2100".as_ptr(), signature: c"3n".as_ptr(), types: NONE.0.as_ptr() },
];
static WP_COLOR_MANAGER_V1_EVENTS: [Message; 5] = [
    Message { name: c"supported_intent".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"supported_feature".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"supported_tf_named".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"supported_primaries_named".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"done".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
pub static WP_COLOR_MANAGER_V1: Interface = Interface {
    name: c"wp_color_manager_v1".as_ptr(),
    version: 3,
    method_count: 9,
    methods: &raw const WP_COLOR_MANAGER_V1_REQUESTS as *const Message,
    event_count: 5,
    events: &raw const WP_COLOR_MANAGER_V1_EVENTS as *const Message,
};
says!(WpColorManagerV1, WP_COLOR_MANAGER_V1, 2, WpColorManagerV1Event);
impl WpColorManagerV1 {
    pub const RENDER_INTENT_PERCEPTUAL: u32 = 0;
    pub const RENDER_INTENT_RELATIVE: u32 = 1;
    pub const RENDER_INTENT_SATURATION: u32 = 2;
    pub const RENDER_INTENT_ABSOLUTE: u32 = 3;
    pub const RENDER_INTENT_RELATIVE_BPC: u32 = 4;
    pub const RENDER_INTENT_ABSOLUTE_NO_ADAPTATION: u32 = 5;
    pub const FEATURE_ICC_V2_V4: u32 = 0;
    pub const FEATURE_PARAMETRIC: u32 = 1;
    pub const FEATURE_SET_PRIMARIES: u32 = 2;
    pub const FEATURE_SET_TF_POWER: u32 = 3;
    pub const FEATURE_SET_LUMINANCES: u32 = 4;
    pub const FEATURE_SET_MASTERING_DISPLAY_PRIMARIES: u32 = 5;
    pub const FEATURE_EXTENDED_TARGET_VOLUME: u32 = 6;
    pub const FEATURE_WINDOWS_SCRGB: u32 = 7;
    pub const FEATURE_WINDOWS_BT2100: u32 = 8;
    pub const PRIMARIES_SRGB: u32 = 1;
    pub const PRIMARIES_PAL_M: u32 = 2;
    pub const PRIMARIES_PAL: u32 = 3;
    pub const PRIMARIES_NTSC: u32 = 4;
    pub const PRIMARIES_GENERIC_FILM: u32 = 5;
    pub const PRIMARIES_BT2020: u32 = 6;
    pub const PRIMARIES_CIE1931_XYZ: u32 = 7;
    pub const PRIMARIES_DCI_P3: u32 = 8;
    pub const PRIMARIES_DISPLAY_P3: u32 = 9;
    pub const PRIMARIES_ADOBE_RGB: u32 = 10;
    pub const TRANSFER_FUNCTION_BT1886: u32 = 1;
    pub const TRANSFER_FUNCTION_GAMMA22: u32 = 2;
    pub const TRANSFER_FUNCTION_GAMMA28: u32 = 3;
    pub const TRANSFER_FUNCTION_ST240: u32 = 4;
    pub const TRANSFER_FUNCTION_EXT_LINEAR: u32 = 5;
    pub const TRANSFER_FUNCTION_LOG_100: u32 = 6;
    pub const TRANSFER_FUNCTION_LOG_316: u32 = 7;
    pub const TRANSFER_FUNCTION_XVYCC: u32 = 8;
    pub const TRANSFER_FUNCTION_SRGB: u32 = 9;
    pub const TRANSFER_FUNCTION_EXT_SRGB: u32 = 10;
    pub const TRANSFER_FUNCTION_ST2084_PQ: u32 = 11;
    pub const TRANSFER_FUNCTION_ST428: u32 = 12;
    pub const TRANSFER_FUNCTION_HLG: u32 = 13;
    pub const TRANSFER_FUNCTION_COMPOUND_POWER_2_4: u32 = 14;
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum WpColorManagerV1Event {
    SupportedIntent { render_intent: u32 },
    SupportedFeature { feature: u32 },
    SupportedTfNamed { tf: u32 },
    SupportedPrimariesNamed { primaries: u32 },
    Done,
}
impl WpColorManagerV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::SupportedIntent { render_intent: a.positive(0) },
            1 => Self::SupportedFeature { feature: a.positive(0) },
            2 => Self::SupportedTfNamed { tf: a.positive(0) },
            3 => Self::SupportedPrimariesNamed { primaries: a.positive(0) },
            4 => Self::Done,
            _ => return None,
        })
    }
}
// ---- ext_background_effect_manager_v1
static EXT_BACKGROUND_EFFECT_MANAGER_V1_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_background_effect".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const EXT_BACKGROUND_EFFECT_SURFACE_V1, &raw const WL_SURFACE] as &[*const Interface] }
            .as_ptr(),
    },
];
static EXT_BACKGROUND_EFFECT_MANAGER_V1_EVENTS: [Message; 1] =
    [Message { name: c"capabilities".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static EXT_BACKGROUND_EFFECT_MANAGER_V1: Interface = Interface {
    name: c"ext_background_effect_manager_v1".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const EXT_BACKGROUND_EFFECT_MANAGER_V1_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const EXT_BACKGROUND_EFFECT_MANAGER_V1_EVENTS as *const Message,
};
says!(ExtBackgroundEffectManagerV1, EXT_BACKGROUND_EFFECT_MANAGER_V1, 1, ExtBackgroundEffectManagerV1Event);
impl ExtBackgroundEffectManagerV1 {
    pub const CAPABILITY_BLUR: u32 = 1;
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_background_effect(self, surface: WlSurface) -> ExtBackgroundEffectSurfaceV1 {
        ExtBackgroundEffectSurfaceV1(self.0.make(
            1,
            &mut [no(), object(surface)],
            &EXT_BACKGROUND_EFFECT_SURFACE_V1,
            self.0.version(),
        ))
    }
}
#[derive(Debug)]
pub enum ExtBackgroundEffectManagerV1Event {
    Capabilities { flags: u32 },
}
impl ExtBackgroundEffectManagerV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Capabilities { flags: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- ext_background_effect_surface_v1
static EXT_BACKGROUND_EFFECT_SURFACE_V1_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"set_blur_region".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const WL_REGION] as &[*const Interface] }.as_ptr(),
    },
];
pub static EXT_BACKGROUND_EFFECT_SURFACE_V1: Interface = Interface {
    name: c"ext_background_effect_surface_v1".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const EXT_BACKGROUND_EFFECT_SURFACE_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(ExtBackgroundEffectSurfaceV1, EXT_BACKGROUND_EFFECT_SURFACE_V1, 1);
impl ExtBackgroundEffectSurfaceV1 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn set_blur_region(self, region: Option<WlRegion>) {
        self.0.say(1, &mut [region.map_or(no(), object)]);
    }
}
// ---- xdg_activation_v1
static XDG_ACTIVATION_V1_REQUESTS: [Message; 3] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_activation_token".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const XDG_ACTIVATION_TOKEN_V1] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"activate".as_ptr(),
        signature: c"so".as_ptr(),
        types: const { &[null(), &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
];
pub static XDG_ACTIVATION_V1: Interface = Interface {
    name: c"xdg_activation_v1".as_ptr(),
    version: 1,
    method_count: 3,
    methods: &raw const XDG_ACTIVATION_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(XdgActivationV1, XDG_ACTIVATION_V1, 1);
impl XdgActivationV1 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_activation_token(self) -> XdgActivationTokenV1 {
        XdgActivationTokenV1(self.0.make(1, &mut [no()], &XDG_ACTIVATION_TOKEN_V1, self.0.version()))
    }
    pub fn activate(self, token: &str, surface: WlSurface) {
        let token_ = c_text(token);
        self.0.say(2, &mut [text(&token_), object(surface)]);
    }
}
// ---- xdg_activation_token_v1
static XDG_ACTIVATION_TOKEN_V1_REQUESTS: [Message; 5] = [
    Message {
        name: c"set_serial".as_ptr(),
        signature: c"uo".as_ptr(),
        types: const { &[null(), &raw const WL_SEAT] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"set_app_id".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"set_surface".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"commit".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
static XDG_ACTIVATION_TOKEN_V1_EVENTS: [Message; 1] =
    [Message { name: c"done".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() }];
pub static XDG_ACTIVATION_TOKEN_V1: Interface = Interface {
    name: c"xdg_activation_token_v1".as_ptr(),
    version: 1,
    method_count: 5,
    methods: &raw const XDG_ACTIVATION_TOKEN_V1_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const XDG_ACTIVATION_TOKEN_V1_EVENTS as *const Message,
};
says!(XdgActivationTokenV1, XDG_ACTIVATION_TOKEN_V1, 1, XdgActivationTokenV1Event);
impl XdgActivationTokenV1 {
    pub fn set_serial(self, serial: u32, seat: WlSeat) {
        self.0.say(0, &mut [positive(serial), object(seat)]);
    }
    pub fn set_app_id(self, app_id: &str) {
        let app_id_ = c_text(app_id);
        self.0.say(1, &mut [text(&app_id_)]);
    }
    pub fn set_surface(self, surface: WlSurface) {
        self.0.say(2, &mut [object(surface)]);
    }
    pub fn commit(self) {
        self.0.say(3, &mut []);
    }
    pub fn destroy(self) {
        self.0.say(4, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum XdgActivationTokenV1Event {
    Done { token: String },
}
impl XdgActivationTokenV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Done { token: a.text(0) },
            _ => return None,
        })
    }
}
// ---- zxdg_decoration_manager_v1
static ZXDG_DECORATION_MANAGER_V1_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_toplevel_decoration".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const ZXDG_TOPLEVEL_DECORATION_V1, &raw const XDG_TOPLEVEL] as &[*const Interface] }
            .as_ptr(),
    },
];
pub static ZXDG_DECORATION_MANAGER_V1: Interface = Interface {
    name: c"zxdg_decoration_manager_v1".as_ptr(),
    version: 2,
    method_count: 2,
    methods: &raw const ZXDG_DECORATION_MANAGER_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(ZxdgDecorationManagerV1, ZXDG_DECORATION_MANAGER_V1, 1);
impl ZxdgDecorationManagerV1 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_toplevel_decoration(self, toplevel: XdgToplevel) -> ZxdgToplevelDecorationV1 {
        ZxdgToplevelDecorationV1(self.0.make(
            1,
            &mut [no(), object(toplevel)],
            &ZXDG_TOPLEVEL_DECORATION_V1,
            self.0.version(),
        ))
    }
}
// ---- zxdg_toplevel_decoration_v1
static ZXDG_TOPLEVEL_DECORATION_V1_REQUESTS: [Message; 3] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_mode".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"unset_mode".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
static ZXDG_TOPLEVEL_DECORATION_V1_EVENTS: [Message; 1] =
    [Message { name: c"configure".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() }];
pub static ZXDG_TOPLEVEL_DECORATION_V1: Interface = Interface {
    name: c"zxdg_toplevel_decoration_v1".as_ptr(),
    version: 2,
    method_count: 3,
    methods: &raw const ZXDG_TOPLEVEL_DECORATION_V1_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const ZXDG_TOPLEVEL_DECORATION_V1_EVENTS as *const Message,
};
says!(ZxdgToplevelDecorationV1, ZXDG_TOPLEVEL_DECORATION_V1, 1, ZxdgToplevelDecorationV1Event);
impl ZxdgToplevelDecorationV1 {
    pub const MODE_CLIENT_SIDE: u32 = 1;
    pub const MODE_SERVER_SIDE: u32 = 2;
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn set_mode(self, mode: u32) {
        self.0.say(1, &mut [positive(mode)]);
    }
    pub fn unset_mode(self) {
        self.0.say(2, &mut []);
    }
}
#[derive(Debug)]
pub enum ZxdgToplevelDecorationV1Event {
    Configure { mode: u32 },
}
impl ZxdgToplevelDecorationV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Configure { mode: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- zwp_text_input_v3
static ZWP_TEXT_INPUT_V3_REQUESTS: [Message; 11] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"enable".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"disable".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_surrounding_text".as_ptr(), signature: c"sii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_text_change_cause".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_content_type".as_ptr(), signature: c"uu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_cursor_rectangle".as_ptr(), signature: c"iiii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"commit".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_available_actions".as_ptr(), signature: c"2a".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"show_input_panel".as_ptr(), signature: c"2".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"hide_input_panel".as_ptr(), signature: c"2".as_ptr(), types: NONE.0.as_ptr() },
];
static ZWP_TEXT_INPUT_V3_EVENTS: [Message; 9] = [
    Message {
        name: c"enter".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"leave".as_ptr(),
        signature: c"o".as_ptr(),
        types: const { &[&raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"preedit_string".as_ptr(), signature: c"?sii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"commit_string".as_ptr(), signature: c"?s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"delete_surrounding_text".as_ptr(), signature: c"uu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"done".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"action".as_ptr(), signature: c"2uu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"language".as_ptr(), signature: c"2s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"preedit_hint".as_ptr(), signature: c"2uuu".as_ptr(), types: NONE.0.as_ptr() },
];
pub static ZWP_TEXT_INPUT_V3: Interface = Interface {
    name: c"zwp_text_input_v3".as_ptr(),
    version: 2,
    method_count: 11,
    methods: &raw const ZWP_TEXT_INPUT_V3_REQUESTS as *const Message,
    event_count: 9,
    events: &raw const ZWP_TEXT_INPUT_V3_EVENTS as *const Message,
};
says!(ZwpTextInputV3, ZWP_TEXT_INPUT_V3, 1, ZwpTextInputV3Event);
impl ZwpTextInputV3 {
    pub const CHANGE_CAUSE_INPUT_METHOD: u32 = 0;
    pub const CHANGE_CAUSE_OTHER: u32 = 1;
    pub const CONTENT_HINT_NONE: u32 = 0x0;
    pub const CONTENT_HINT_COMPLETION: u32 = 0x1;
    pub const CONTENT_HINT_SPELLCHECK: u32 = 0x2;
    pub const CONTENT_HINT_AUTO_CAPITALIZATION: u32 = 0x4;
    pub const CONTENT_HINT_LOWERCASE: u32 = 0x8;
    pub const CONTENT_HINT_UPPERCASE: u32 = 0x10;
    pub const CONTENT_HINT_TITLECASE: u32 = 0x20;
    pub const CONTENT_HINT_HIDDEN_TEXT: u32 = 0x40;
    pub const CONTENT_HINT_SENSITIVE_DATA: u32 = 0x80;
    pub const CONTENT_HINT_LATIN: u32 = 0x100;
    pub const CONTENT_HINT_MULTILINE: u32 = 0x200;
    pub const CONTENT_HINT_ON_SCREEN_INPUT_PROVIDED: u32 = 0x400;
    pub const CONTENT_HINT_NO_EMOJI: u32 = 0x800;
    pub const CONTENT_HINT_PREEDIT_SHOWN: u32 = 0x1000;
    pub const CONTENT_PURPOSE_NORMAL: u32 = 0;
    pub const CONTENT_PURPOSE_ALPHA: u32 = 1;
    pub const CONTENT_PURPOSE_DIGITS: u32 = 2;
    pub const CONTENT_PURPOSE_NUMBER: u32 = 3;
    pub const CONTENT_PURPOSE_PHONE: u32 = 4;
    pub const CONTENT_PURPOSE_URL: u32 = 5;
    pub const CONTENT_PURPOSE_EMAIL: u32 = 6;
    pub const CONTENT_PURPOSE_NAME: u32 = 7;
    pub const CONTENT_PURPOSE_PASSWORD: u32 = 8;
    pub const CONTENT_PURPOSE_PIN: u32 = 9;
    pub const CONTENT_PURPOSE_DATE: u32 = 10;
    pub const CONTENT_PURPOSE_TIME: u32 = 11;
    pub const CONTENT_PURPOSE_DATETIME: u32 = 12;
    pub const CONTENT_PURPOSE_TERMINAL: u32 = 13;
    pub const ACTION_NONE: u32 = 0;
    pub const ACTION_SUBMIT: u32 = 1;
    pub const PREEDIT_HINT_WHOLE: u32 = 1;
    pub const PREEDIT_HINT_SELECTION: u32 = 2;
    pub const PREEDIT_HINT_PREDICTION: u32 = 3;
    pub const PREEDIT_HINT_PREFIX: u32 = 4;
    pub const PREEDIT_HINT_SUFFIX: u32 = 5;
    pub const PREEDIT_HINT_SPELLING_ERROR: u32 = 6;
    pub const PREEDIT_HINT_COMPOSE_ERROR: u32 = 7;
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn enable(self) {
        self.0.say(1, &mut []);
    }
    pub fn disable(self) {
        self.0.say(2, &mut []);
    }
    pub fn set_surrounding_text(self, what: &str, cursor: i32, anchor: i32) {
        let what_ = c_text(what);
        self.0.say(3, &mut [text(&what_), number(cursor), number(anchor)]);
    }
    pub fn set_text_change_cause(self, cause: u32) {
        self.0.say(4, &mut [positive(cause)]);
    }
    pub fn set_content_type(self, hint: u32, purpose: u32) {
        self.0.say(5, &mut [positive(hint), positive(purpose)]);
    }
    pub fn set_cursor_rectangle(self, x: i32, y: i32, width: i32, height: i32) {
        self.0.say(6, &mut [number(x), number(y), number(width), number(height)]);
    }
    pub fn commit(self) {
        self.0.say(7, &mut []);
    }
}
#[derive(Debug)]
pub enum ZwpTextInputV3Event {
    Enter { surface: Option<WlSurface> },
    Leave { surface: Option<WlSurface> },
    PreeditString { text: String, cursor_begin: i32, cursor_end: i32 },
    CommitString { text: String },
    DeleteSurroundingText { before_length: u32, after_length: u32 },
    Done { serial: u32 },
}
impl ZwpTextInputV3Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Enter { surface: a.object(0).map(WlSurface) },
            1 => Self::Leave { surface: a.object(0).map(WlSurface) },
            2 => Self::PreeditString { text: a.text(0), cursor_begin: a.number(1), cursor_end: a.number(2) },
            3 => Self::CommitString { text: a.text(0) },
            4 => Self::DeleteSurroundingText { before_length: a.positive(0), after_length: a.positive(1) },
            5 => Self::Done { serial: a.positive(0) },
            _ => return None,
        })
    }
}
// ---- zwp_text_input_manager_v3
static ZWP_TEXT_INPUT_MANAGER_V3_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"get_text_input".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const ZWP_TEXT_INPUT_V3, &raw const WL_SEAT] as &[*const Interface] }.as_ptr(),
    },
];
pub static ZWP_TEXT_INPUT_MANAGER_V3: Interface = Interface {
    name: c"zwp_text_input_manager_v3".as_ptr(),
    version: 2,
    method_count: 2,
    methods: &raw const ZWP_TEXT_INPUT_MANAGER_V3_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(ZwpTextInputManagerV3, ZWP_TEXT_INPUT_MANAGER_V3, 1);
impl ZwpTextInputManagerV3 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn get_text_input(self, seat: WlSeat) -> ZwpTextInputV3 {
        ZwpTextInputV3(self.0.make(1, &mut [no(), object(seat)], &ZWP_TEXT_INPUT_V3, self.0.version()))
    }
}
// ---- zwp_primary_selection_device_manager_v1
static ZWP_PRIMARY_SELECTION_DEVICE_MANAGER_V1_REQUESTS: [Message; 3] = [
    Message {
        name: c"create_source".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const ZWP_PRIMARY_SELECTION_SOURCE_V1] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"get_device".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const ZWP_PRIMARY_SELECTION_DEVICE_V1, &raw const WL_SEAT] as &[*const Interface] }
            .as_ptr(),
    },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
pub static ZWP_PRIMARY_SELECTION_DEVICE_MANAGER_V1: Interface = Interface {
    name: c"zwp_primary_selection_device_manager_v1".as_ptr(),
    version: 1,
    method_count: 3,
    methods: &raw const ZWP_PRIMARY_SELECTION_DEVICE_MANAGER_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(ZwpPrimarySelectionDeviceManagerV1, ZWP_PRIMARY_SELECTION_DEVICE_MANAGER_V1, 1);
impl ZwpPrimarySelectionDeviceManagerV1 {
    pub fn create_source(self) -> ZwpPrimarySelectionSourceV1 {
        ZwpPrimarySelectionSourceV1(self.0.make(0, &mut [no()], &ZWP_PRIMARY_SELECTION_SOURCE_V1, self.0.version()))
    }
    pub fn get_device(self, seat: WlSeat) -> ZwpPrimarySelectionDeviceV1 {
        ZwpPrimarySelectionDeviceV1(self.0.make(
            1,
            &mut [no(), object(seat)],
            &ZWP_PRIMARY_SELECTION_DEVICE_V1,
            self.0.version(),
        ))
    }
    pub fn destroy(self) {
        self.0.say(2, &mut []);
        self.0.end();
    }
}
// ---- zwp_primary_selection_device_v1
static ZWP_PRIMARY_SELECTION_DEVICE_V1_REQUESTS: [Message; 2] = [
    Message {
        name: c"set_selection".as_ptr(),
        signature: c"?ou".as_ptr(),
        types: const { &[&raw const ZWP_PRIMARY_SELECTION_SOURCE_V1, null()] as &[*const Interface] }.as_ptr(),
    },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
static ZWP_PRIMARY_SELECTION_DEVICE_V1_EVENTS: [Message; 2] = [
    Message {
        name: c"data_offer".as_ptr(),
        signature: c"n".as_ptr(),
        types: const { &[&raw const ZWP_PRIMARY_SELECTION_OFFER_V1] as &[*const Interface] }.as_ptr(),
    },
    Message {
        name: c"selection".as_ptr(),
        signature: c"?o".as_ptr(),
        types: const { &[&raw const ZWP_PRIMARY_SELECTION_OFFER_V1] as &[*const Interface] }.as_ptr(),
    },
];
pub static ZWP_PRIMARY_SELECTION_DEVICE_V1: Interface = Interface {
    name: c"zwp_primary_selection_device_v1".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const ZWP_PRIMARY_SELECTION_DEVICE_V1_REQUESTS as *const Message,
    event_count: 2,
    events: &raw const ZWP_PRIMARY_SELECTION_DEVICE_V1_EVENTS as *const Message,
};
says!(ZwpPrimarySelectionDeviceV1, ZWP_PRIMARY_SELECTION_DEVICE_V1, 1, ZwpPrimarySelectionDeviceV1Event);
impl ZwpPrimarySelectionDeviceV1 {
    pub fn set_selection(self, source: Option<ZwpPrimarySelectionSourceV1>, serial: u32) {
        self.0.say(0, &mut [source.map_or(no(), object), positive(serial)]);
    }
    pub fn destroy(self) {
        self.0.say(1, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum ZwpPrimarySelectionDeviceV1Event {
    DataOffer { offer: Option<ZwpPrimarySelectionOfferV1> },
    Selection { id: Option<ZwpPrimarySelectionOfferV1> },
}
impl ZwpPrimarySelectionDeviceV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::DataOffer { offer: a.object(0).map(ZwpPrimarySelectionOfferV1) },
            1 => Self::Selection { id: a.object(0).map(ZwpPrimarySelectionOfferV1) },
            _ => return None,
        })
    }
}
// ---- zwp_primary_selection_offer_v1
static ZWP_PRIMARY_SELECTION_OFFER_V1_REQUESTS: [Message; 2] = [
    Message { name: c"receive".as_ptr(), signature: c"sh".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
static ZWP_PRIMARY_SELECTION_OFFER_V1_EVENTS: [Message; 1] =
    [Message { name: c"offer".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() }];
pub static ZWP_PRIMARY_SELECTION_OFFER_V1: Interface = Interface {
    name: c"zwp_primary_selection_offer_v1".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const ZWP_PRIMARY_SELECTION_OFFER_V1_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const ZWP_PRIMARY_SELECTION_OFFER_V1_EVENTS as *const Message,
};
says!(ZwpPrimarySelectionOfferV1, ZWP_PRIMARY_SELECTION_OFFER_V1, 1, ZwpPrimarySelectionOfferV1Event);
impl ZwpPrimarySelectionOfferV1 {
    pub fn receive(self, mime_type: &str, fd: BorrowedFd) {
        let mime_type_ = c_text(mime_type);
        self.0.say(0, &mut [text(&mime_type_), number(fd.as_raw_fd())]);
    }
    pub fn destroy(self) {
        self.0.say(1, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum ZwpPrimarySelectionOfferV1Event {
    Offer { mime_type: String },
}
impl ZwpPrimarySelectionOfferV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Offer { mime_type: a.text(0) },
            _ => return None,
        })
    }
}
// ---- zwp_primary_selection_source_v1
static ZWP_PRIMARY_SELECTION_SOURCE_V1_REQUESTS: [Message; 2] = [
    Message { name: c"offer".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
static ZWP_PRIMARY_SELECTION_SOURCE_V1_EVENTS: [Message; 2] = [
    Message { name: c"send".as_ptr(), signature: c"sh".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"cancelled".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
pub static ZWP_PRIMARY_SELECTION_SOURCE_V1: Interface = Interface {
    name: c"zwp_primary_selection_source_v1".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const ZWP_PRIMARY_SELECTION_SOURCE_V1_REQUESTS as *const Message,
    event_count: 2,
    events: &raw const ZWP_PRIMARY_SELECTION_SOURCE_V1_EVENTS as *const Message,
};
says!(ZwpPrimarySelectionSourceV1, ZWP_PRIMARY_SELECTION_SOURCE_V1, 1, ZwpPrimarySelectionSourceV1Event);
impl ZwpPrimarySelectionSourceV1 {
    pub fn offer(self, mime_type: &str) {
        let mime_type_ = c_text(mime_type);
        self.0.say(0, &mut [text(&mime_type_)]);
    }
    pub fn destroy(self) {
        self.0.say(1, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum ZwpPrimarySelectionSourceV1Event {
    Send { mime_type: String, fd: OwnedFd },
    Cancelled,
}
impl ZwpPrimarySelectionSourceV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Send { mime_type: a.text(0), fd: a.file(1) },
            1 => Self::Cancelled,
            _ => return None,
        })
    }
}
// ---- zxdg_exporter_v2
static ZXDG_EXPORTER_V2_REQUESTS: [Message; 2] = [
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message {
        name: c"export_toplevel".as_ptr(),
        signature: c"no".as_ptr(),
        types: const { &[&raw const ZXDG_EXPORTED_V2, &raw const WL_SURFACE] as &[*const Interface] }.as_ptr(),
    },
];
pub static ZXDG_EXPORTER_V2: Interface = Interface {
    name: c"zxdg_exporter_v2".as_ptr(),
    version: 1,
    method_count: 2,
    methods: &raw const ZXDG_EXPORTER_V2_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(ZxdgExporterV2, ZXDG_EXPORTER_V2, 1);
impl ZxdgExporterV2 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
    pub fn export_toplevel(self, surface: WlSurface) -> ZxdgExportedV2 {
        ZxdgExportedV2(self.0.make(1, &mut [no(), object(surface)], &ZXDG_EXPORTED_V2, self.0.version()))
    }
}
// ---- zxdg_exported_v2
static ZXDG_EXPORTED_V2_REQUESTS: [Message; 1] =
    [Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() }];
static ZXDG_EXPORTED_V2_EVENTS: [Message; 1] =
    [Message { name: c"handle".as_ptr(), signature: c"s".as_ptr(), types: NONE.0.as_ptr() }];
pub static ZXDG_EXPORTED_V2: Interface = Interface {
    name: c"zxdg_exported_v2".as_ptr(),
    version: 1,
    method_count: 1,
    methods: &raw const ZXDG_EXPORTED_V2_REQUESTS as *const Message,
    event_count: 1,
    events: &raw const ZXDG_EXPORTED_V2_EVENTS as *const Message,
};
says!(ZxdgExportedV2, ZXDG_EXPORTED_V2, 1, ZxdgExportedV2Event);
impl ZxdgExportedV2 {
    pub fn destroy(self) {
        self.0.say(0, &mut []);
        self.0.end();
    }
}
#[derive(Debug)]
pub enum ZxdgExportedV2Event {
    Handle { handle: String },
}
impl ZxdgExportedV2Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Handle { handle: a.text(0) },
            _ => return None,
        })
    }
}
// ---- zwlr_layer_shell_v1
static ZWLR_LAYER_SHELL_V1_REQUESTS: [Message; 2] = [
    Message {
        name: c"get_layer_surface".as_ptr(),
        signature: c"no?ous".as_ptr(),
        types: const {
            &[&raw const ZWLR_LAYER_SURFACE_V1, &raw const WL_SURFACE, &raw const WL_OUTPUT, null(), null()]
                as &[*const Interface]
        }
        .as_ptr(),
    },
    Message { name: c"destroy".as_ptr(), signature: c"3".as_ptr(), types: NONE.0.as_ptr() },
];
pub static ZWLR_LAYER_SHELL_V1: Interface = Interface {
    name: c"zwlr_layer_shell_v1".as_ptr(),
    version: 5,
    method_count: 2,
    methods: &raw const ZWLR_LAYER_SHELL_V1_REQUESTS as *const Message,
    event_count: 0,
    events: null(),
};
says!(ZwlrLayerShellV1, ZWLR_LAYER_SHELL_V1, 4);
impl ZwlrLayerShellV1 {
    pub const LAYER_BACKGROUND: u32 = 0;
    pub const LAYER_BOTTOM: u32 = 1;
    pub const LAYER_TOP: u32 = 2;
    pub const LAYER_OVERLAY: u32 = 3;
    pub fn get_layer_surface(
        self,
        surface: WlSurface,
        output: Option<WlOutput>,
        layer: u32,
        namespace: &str,
    ) -> ZwlrLayerSurfaceV1 {
        let namespace_ = c_text(namespace);
        ZwlrLayerSurfaceV1(self.0.make(
            0,
            &mut [no(), object(surface), output.map_or(no(), object), positive(layer), text(&namespace_)],
            &ZWLR_LAYER_SURFACE_V1,
            self.0.version(),
        ))
    }
    pub fn destroy(self) {
        if self.0.version() >= 3 {
            self.0.say(1, &mut []);
        }
        self.0.end();
    }
}
// ---- zwlr_layer_surface_v1
static ZWLR_LAYER_SURFACE_V1_REQUESTS: [Message; 10] = [
    Message { name: c"set_size".as_ptr(), signature: c"uu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_anchor".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_exclusive_zone".as_ptr(), signature: c"i".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_margin".as_ptr(), signature: c"iiii".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_keyboard_interactivity".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"get_popup".as_ptr(), signature: c"o".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"ack_configure".as_ptr(), signature: c"u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"destroy".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_layer".as_ptr(), signature: c"2u".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"set_exclusive_edge".as_ptr(), signature: c"5u".as_ptr(), types: NONE.0.as_ptr() },
];
static ZWLR_LAYER_SURFACE_V1_EVENTS: [Message; 2] = [
    Message { name: c"configure".as_ptr(), signature: c"uuu".as_ptr(), types: NONE.0.as_ptr() },
    Message { name: c"closed".as_ptr(), signature: c"".as_ptr(), types: NONE.0.as_ptr() },
];
pub static ZWLR_LAYER_SURFACE_V1: Interface = Interface {
    name: c"zwlr_layer_surface_v1".as_ptr(),
    version: 5,
    method_count: 10,
    methods: &raw const ZWLR_LAYER_SURFACE_V1_REQUESTS as *const Message,
    event_count: 2,
    events: &raw const ZWLR_LAYER_SURFACE_V1_EVENTS as *const Message,
};
says!(ZwlrLayerSurfaceV1, ZWLR_LAYER_SURFACE_V1, 4, ZwlrLayerSurfaceV1Event);
impl ZwlrLayerSurfaceV1 {
    pub const KEYBOARD_INTERACTIVITY_NONE: u32 = 0;
    pub const KEYBOARD_INTERACTIVITY_EXCLUSIVE: u32 = 1;
    pub const KEYBOARD_INTERACTIVITY_ON_DEMAND: u32 = 2;
    pub const ANCHOR_TOP: u32 = 1;
    pub const ANCHOR_BOTTOM: u32 = 2;
    pub const ANCHOR_LEFT: u32 = 4;
    pub const ANCHOR_RIGHT: u32 = 8;
    pub fn set_size(self, width: u32, height: u32) {
        self.0.say(0, &mut [positive(width), positive(height)]);
    }
    pub fn set_anchor(self, anchor: u32) {
        self.0.say(1, &mut [positive(anchor)]);
    }
    pub fn set_exclusive_zone(self, zone: i32) {
        self.0.say(2, &mut [number(zone)]);
    }
    pub fn set_margin(self, top: i32, right: i32, bottom: i32, left: i32) {
        self.0.say(3, &mut [number(top), number(right), number(bottom), number(left)]);
    }
    pub fn set_keyboard_interactivity(self, keyboard_interactivity: u32) {
        self.0.say(4, &mut [positive(keyboard_interactivity)]);
    }
    pub fn ack_configure(self, serial: u32) {
        self.0.say(6, &mut [positive(serial)]);
    }
    pub fn destroy(self) {
        self.0.say(7, &mut []);
        self.0.end();
    }
    pub fn set_layer(self, layer: u32) {
        self.0.say(8, &mut [positive(layer)]);
    }
}
#[derive(Debug)]
pub enum ZwlrLayerSurfaceV1Event {
    Configure { serial: u32, width: u32, height: u32 },
    Closed,
}
impl ZwlrLayerSurfaceV1Event {
    fn read(n: u32, a: &Arguments) -> Option<Self> {
        Some(match n {
            0 => Self::Configure { serial: a.positive(0), width: a.positive(1), height: a.positive(2) },
            1 => Self::Closed,
            _ => return None,
        })
    }
}
