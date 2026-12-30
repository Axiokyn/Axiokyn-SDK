//! What is used of Vulkan, as its headers have it.

use axiokyn_base::functions;
use std::ffi::{c_char, c_void};

/// What the driver makes: a pointer or a number.
pub type P = *mut c_void;
pub type H = u64;
pub type R = i32;

/// The numbers of each one, `new` with its own kind and the rest at zero.
macro_rules! structs {
    ($($name:ident $(= $kind:literal)? { $($f:ident: $t:ty),* $(,)? })*) => { $(
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub struct $name { $(pub $f: $t),* }
        impl Default for $name {
            fn default() -> Self {
                // SAFETY: numbers and pointers, that can all be zero.
                #[allow(unused_mut)]
                let mut s: Self = unsafe { std::mem::zeroed() };
                $(s.kind = $kind;)?
                s
            }
        }
    )* };
}

structs! {
    ApplicationInfo = 0 { kind: u32, next: *const c_void, name: *const c_char, version: u32, engine: *const c_char, engine_version: u32, api: u32 }
    InstanceInfo = 1 { kind: u32, next: *const c_void, flags: u32, application: *const ApplicationInfo, layer_count: u32, layers: *const *const c_char, extension_count: u32, extensions: *const *const c_char }
    QueueInfo = 2 { kind: u32, next: *const c_void, flags: u32, family: u32, count: u32, priorities: *const f32 }
    DeviceInfo = 3 { kind: u32, next: *const c_void, flags: u32, queue_count: u32, queues: *const QueueInfo, layer_count: u32, layers: *const *const c_char, extension_count: u32, extensions: *const *const c_char, features: *const c_void }
    SubmitInfo = 4 { kind: u32, next: *const c_void, wait_count: u32, waits: *const H, stages: *const u32, command_count: u32, commands: *const P, signal_count: u32, signals: *const H }
    AllocateInfo = 5 { kind: u32, next: *const c_void, size: u64, memory_type: u32 }
    FenceInfo = 8 { kind: u32, next: *const c_void, flags: u32 }
    SemaphoreInfo = 9 { kind: u32, next: *const c_void, flags: u32 }
    BufferInfo = 12 { kind: u32, next: *const c_void, flags: u32, size: u64, usage: u32, sharing: u32, family_count: u32, families: *const u32 }
    ImageInfo = 14 { kind: u32, next: *const c_void, flags: u32, dimensions: u32, format: u32, extent: [u32; 3], levels: u32, layers: u32, samples: u32, tiling: u32, usage: u32, sharing: u32, family_count: u32, families: *const u32, layout: u32 }
    ViewInfo = 15 { kind: u32, next: *const c_void, flags: u32, image: H, dimensions: u32, format: u32, swizzle: [u32; 4], range: Range }
    ShaderInfo = 16 { kind: u32, next: *const c_void, flags: u32, size: usize, code: *const u32 }
    StageInfo = 18 { kind: u32, next: *const c_void, flags: u32, stage: u32, module: H, name: *const c_char, constants: *const c_void }
    VertexInfo = 19 { kind: u32, next: *const c_void, flags: u32, binding_count: u32, bindings: *const c_void, attribute_count: u32, attributes: *const c_void }
    AssemblyInfo = 20 { kind: u32, next: *const c_void, flags: u32, topology: u32, restart: u32 }
    ViewportInfo = 22 { kind: u32, next: *const c_void, flags: u32, viewport_count: u32, viewports: *const Viewport, scissor_count: u32, scissors: *const Area }
    RasterInfo = 23 { kind: u32, next: *const c_void, flags: u32, depth_clamp: u32, discard: u32, polygon: u32, cull: u32, front: u32, bias: u32, bias_constant: f32, bias_clamp: f32, bias_slope: f32, line_width: f32 }
    SamplesInfo = 24 { kind: u32, next: *const c_void, flags: u32, samples: u32, shading: u32, least: f32, mask: *const u32, alpha_to_coverage: u32, alpha_to_one: u32 }
    BlendAttachment { enable: u32, source: u32, destination: u32, operation: u32, source_alpha: u32, destination_alpha: u32, operation_alpha: u32, write: u32 }
    BlendInfo = 26 { kind: u32, next: *const c_void, flags: u32, logic: u32, logic_operation: u32, attachment_count: u32, attachments: *const BlendAttachment, constants: [f32; 4] }
    DynamicInfo = 27 { kind: u32, next: *const c_void, flags: u32, count: u32, states: *const u32 }
    PipelineInfo = 28 { kind: u32, next: *const c_void, flags: u32, stage_count: u32, stages: *const StageInfo, vertex: *const VertexInfo, assembly: *const AssemblyInfo, tessellation: *const c_void, viewport: *const ViewportInfo, raster: *const RasterInfo, samples: *const SamplesInfo, depth: *const c_void, blend: *const BlendInfo, dynamic: *const DynamicInfo, layout: H, pass: H, subpass: u32, base: H, base_index: i32 }
    PushRange { stages: u32, offset: u32, size: u32 }
    LayoutInfo = 30 { kind: u32, next: *const c_void, flags: u32, set_count: u32, sets: *const H, push_count: u32, push: *const PushRange }
    Binding { binding: u32, kind: u32, count: u32, stages: u32, samplers: *const H }
    SetLayoutInfo = 32 { kind: u32, next: *const c_void, flags: u32, count: u32, bindings: *const Binding }
    PoolSize { kind: u32, count: u32 }
    PoolInfo = 33 { kind: u32, next: *const c_void, flags: u32, sets: u32, size_count: u32, sizes: *const PoolSize }
    SetInfo = 34 { kind: u32, next: *const c_void, pool: H, count: u32, layouts: *const H }
    ImageBinding { sampler: H, view: H, layout: u32 }
    BufferBinding { buffer: H, offset: u64, range: u64 }
    Write = 35 { kind: u32, next: *const c_void, set: H, binding: u32, element: u32, count: u32, what: u32, images: *const ImageBinding, buffers: *const BufferBinding, texels: *const H }
    FramebufferInfo = 37 { kind: u32, next: *const c_void, flags: u32, pass: H, count: u32, views: *const H, width: u32, height: u32, layers: u32 }
    Attachment { flags: u32, format: u32, samples: u32, load: u32, store: u32, stencil_load: u32, stencil_store: u32, before: u32, after: u32 }
    Reference { attachment: u32, layout: u32 }
    Subpass { flags: u32, bind: u32, input_count: u32, inputs: *const Reference, color_count: u32, colors: *const Reference, resolves: *const Reference, depth: *const Reference, preserve_count: u32, preserves: *const u32 }
    PassInfo = 38 { kind: u32, next: *const c_void, flags: u32, attachment_count: u32, attachments: *const Attachment, subpass_count: u32, subpasses: *const Subpass, dependency_count: u32, dependencies: *const c_void }
    CommandPoolInfo = 39 { kind: u32, next: *const c_void, flags: u32, family: u32 }
    CommandsInfo = 40 { kind: u32, next: *const c_void, pool: H, level: u32, count: u32 }
    BeginInfo = 42 { kind: u32, next: *const c_void, flags: u32, inherited: *const c_void }
    BeginPass = 43 { kind: u32, next: *const c_void, pass: H, framebuffer: H, area: Area, clear_count: u32, clears: *const c_void }
    Barrier = 45 { kind: u32, next: *const c_void, from: u32, to: u32, old: u32, new: u32, from_family: u32, to_family: u32, image: H, range: Range }

    Range { aspect: u32, level: u32, levels: u32, layer: u32, layers: u32 }
    Layers { aspect: u32, level: u32, layer: u32, layers: u32 }
    Area { x: i32, y: i32, width: u32, height: u32 }
    Viewport { x: f32, y: f32, width: f32, height: f32, near: f32, far: f32 }
    CopyArea { offset: u64, row: u32, rows: u32, layers: Layers, at: [i32; 3], size: [u32; 3] }
    Blit { from: Layers, from_area: [[i32; 3]; 2], to: Layers, to_area: [[i32; 3]; 2] }
    ClearAttachment { aspect: u32, attachment: u32, color: [f32; 4] }
    ClearArea { area: Area, layer: u32, layers: u32 }
    Requirements { size: u64, alignment: u64, types: u32 }
    Extension { name: [u8; 256], version: u32 }
    QueueFamily { flags: u32, count: u32, timestamp_bits: u32, granularity: [u32; 3] }
    MemoryType { flags: u32, heap: u32 }
    MemoryHeap { size: u64, flags: u32 }
    MemoryProperties { type_count: u32, types: [MemoryType; 32], heap_count: u32, heaps: [MemoryHeap; 16] }
    // With the first of its limits; the rest are not used.
    Properties { api: u32, driver: u32, vendor: u32, device: u32, kind: u32, name: [u8; 256], uuid: [u8; 16], limits: Limits, sparse: [u32; 5] }
    Limits { longest_1d: u32, longest_2d: u32, rest: [u64; 62] }

    SurfaceCapabilities { least: u32, most: u32, extent: [u32; 2], smallest: [u32; 2], largest: [u32; 2], layers: u32, transforms: u32, transform: u32, alphas: u32, usage: u32 }
    SurfaceFormat { format: u32, space: u32 }
    WaylandInfo = 1000006000 { kind: u32, next: *const c_void, flags: u32, display: P, surface: P }
    XlibInfo = 1000004000 { kind: u32, next: *const c_void, flags: u32, display: P, window: std::ffi::c_ulong }
    Win32Info = 1000009000 { kind: u32, next: *const c_void, flags: u32, instance: P, window: P }
    SwapchainInfo = 1000001000 { kind: u32, next: *const c_void, flags: u32, surface: H, count: u32, format: u32, space: u32, extent: [u32; 2], layers: u32, usage: u32, sharing: u32, family_count: u32, families: *const u32, transform: u32, alpha: u32, mode: u32, clipped: u32, old: H }
    PresentInfo = 1000001001 { kind: u32, next: *const c_void, wait_count: u32, waits: *const H, count: u32, swapchains: *const H, images: *const u32, results: *mut R }
    PresentArea { x: i32, y: i32, width: u32, height: u32, layer: u32 }
    PresentRegion { count: u32, areas: *const PresentArea }
    PresentRegions = 1000084000 { kind: u32, next: *const c_void, count: u32, regions: *const PresentRegion }
}

/// Where the driver is told how to ask for memory: always its own way.
type Own = *const c_void;

functions! {
    pub struct Entry {
        fn create_instance as "vkCreateInstance"(*const InstanceInfo, Own, *mut P) -> R;
        fn extensions as "vkEnumerateInstanceExtensionProperties"(*const c_char, *mut u32, *mut Extension) -> R;
    }
}

functions! {
    pub struct Instance {
        fn destroy as "vkDestroyInstance"(P, Own);
        fn cards as "vkEnumeratePhysicalDevices"(P, *mut u32, *mut P) -> R;
        fn properties as "vkGetPhysicalDeviceProperties"(P, *mut Properties);
        fn memory as "vkGetPhysicalDeviceMemoryProperties"(P, *mut MemoryProperties);
        fn families as "vkGetPhysicalDeviceQueueFamilyProperties"(P, *mut u32, *mut QueueFamily);
        fn extensions as "vkEnumerateDeviceExtensionProperties"(P, *const c_char, *mut u32, *mut Extension) -> R;
        fn create_device as "vkCreateDevice"(P, *const DeviceInfo, Own, *mut P) -> R;
        fn device_proc as "vkGetDeviceProcAddr"(P, *const c_char) -> P;
    }
}

functions! {
    /// Only there when the instance was asked for windows.
    pub struct Windows {
        fn destroy_surface as "vkDestroySurfaceKHR"(P, H, Own);
        fn supports as "vkGetPhysicalDeviceSurfaceSupportKHR"(P, u32, H, *mut u32) -> R;
        fn capabilities as "vkGetPhysicalDeviceSurfaceCapabilitiesKHR"(P, H, *mut SurfaceCapabilities) -> R;
        fn formats as "vkGetPhysicalDeviceSurfaceFormatsKHR"(P, H, *mut u32, *mut SurfaceFormat) -> R;
        fn modes as "vkGetPhysicalDeviceSurfacePresentModesKHR"(P, H, *mut u32, *mut u32) -> R;
    }
}

functions! {
    pub struct Swap {
        fn create as "vkCreateSwapchainKHR"(P, *const SwapchainInfo, Own, *mut H) -> R;
        fn destroy as "vkDestroySwapchainKHR"(P, H, Own);
        fn images as "vkGetSwapchainImagesKHR"(P, H, *mut u32, *mut H) -> R;
        fn acquire as "vkAcquireNextImageKHR"(P, H, u64, H, H, *mut u32) -> R;
        fn present as "vkQueuePresentKHR"(P, *const PresentInfo) -> R;
    }
}

functions! {
    pub struct Functions {
        fn destroy as "vkDestroyDevice"(P, Own);
        fn queue as "vkGetDeviceQueue"(P, u32, u32, *mut P);
        fn wait_idle as "vkDeviceWaitIdle"(P) -> R;
        fn submit as "vkQueueSubmit"(P, u32, *const SubmitInfo, H) -> R;
        fn allocate as "vkAllocateMemory"(P, *const AllocateInfo, Own, *mut H) -> R;
        fn free as "vkFreeMemory"(P, H, Own);
        fn map as "vkMapMemory"(P, H, u64, u64, u32, *mut P) -> R;
        fn create_buffer as "vkCreateBuffer"(P, *const BufferInfo, Own, *mut H) -> R;
        fn destroy_buffer as "vkDestroyBuffer"(P, H, Own);
        fn buffer_needs as "vkGetBufferMemoryRequirements"(P, H, *mut Requirements);
        fn bind_buffer as "vkBindBufferMemory"(P, H, H, u64) -> R;
        fn create_image as "vkCreateImage"(P, *const ImageInfo, Own, *mut H) -> R;
        fn destroy_image as "vkDestroyImage"(P, H, Own);
        fn image_needs as "vkGetImageMemoryRequirements"(P, H, *mut Requirements);
        fn bind_image as "vkBindImageMemory"(P, H, H, u64) -> R;
        fn create_view as "vkCreateImageView"(P, *const ViewInfo, Own, *mut H) -> R;
        fn destroy_view as "vkDestroyImageView"(P, H, Own);
        fn create_shader as "vkCreateShaderModule"(P, *const ShaderInfo, Own, *mut H) -> R;
        fn destroy_shader as "vkDestroyShaderModule"(P, H, Own);
        fn create_set_layout as "vkCreateDescriptorSetLayout"(P, *const SetLayoutInfo, Own, *mut H) -> R;
        fn destroy_set_layout as "vkDestroyDescriptorSetLayout"(P, H, Own);
        fn create_layout as "vkCreatePipelineLayout"(P, *const LayoutInfo, Own, *mut H) -> R;
        fn destroy_layout as "vkDestroyPipelineLayout"(P, H, Own);
        fn create_pass as "vkCreateRenderPass"(P, *const PassInfo, Own, *mut H) -> R;
        fn destroy_pass as "vkDestroyRenderPass"(P, H, Own);
        fn create_pipelines as "vkCreateGraphicsPipelines"(P, H, u32, *const PipelineInfo, Own, *mut H) -> R;
        fn destroy_pipeline as "vkDestroyPipeline"(P, H, Own);
        fn create_framebuffer as "vkCreateFramebuffer"(P, *const FramebufferInfo, Own, *mut H) -> R;
        fn destroy_framebuffer as "vkDestroyFramebuffer"(P, H, Own);
        fn create_set_pool as "vkCreateDescriptorPool"(P, *const PoolInfo, Own, *mut H) -> R;
        fn destroy_set_pool as "vkDestroyDescriptorPool"(P, H, Own);
        fn reset_set_pool as "vkResetDescriptorPool"(P, H, u32) -> R;
        fn allocate_sets as "vkAllocateDescriptorSets"(P, *const SetInfo, *mut H) -> R;
        fn update_sets as "vkUpdateDescriptorSets"(P, u32, *const Write, u32, *const c_void);
        fn create_semaphore as "vkCreateSemaphore"(P, *const SemaphoreInfo, Own, *mut H) -> R;
        fn destroy_semaphore as "vkDestroySemaphore"(P, H, Own);
        fn create_fence as "vkCreateFence"(P, *const FenceInfo, Own, *mut H) -> R;
        fn destroy_fence as "vkDestroyFence"(P, H, Own);
        fn wait_fences as "vkWaitForFences"(P, u32, *const H, u32, u64) -> R;
        fn reset_fences as "vkResetFences"(P, u32, *const H) -> R;
        fn create_command_pool as "vkCreateCommandPool"(P, *const CommandPoolInfo, Own, *mut H) -> R;
        fn destroy_command_pool as "vkDestroyCommandPool"(P, H, Own);
        fn allocate_commands as "vkAllocateCommandBuffers"(P, *const CommandsInfo, *mut P) -> R;
        fn begin as "vkBeginCommandBuffer"(P, *const BeginInfo) -> R;
        fn end as "vkEndCommandBuffer"(P) -> R;
        fn barrier as "vkCmdPipelineBarrier"(P, u32, u32, u32, u32, *const c_void, u32, *const c_void, u32, *const Barrier);
        fn copy_to_image as "vkCmdCopyBufferToImage"(P, H, H, u32, u32, *const CopyArea);
        fn copy_to_buffer as "vkCmdCopyImageToBuffer"(P, H, u32, H, u32, *const CopyArea);
        fn blit as "vkCmdBlitImage"(P, H, u32, H, u32, u32, *const Blit, u32);
        fn begin_pass as "vkCmdBeginRenderPass"(P, *const BeginPass, u32);
        fn end_pass as "vkCmdEndRenderPass"(P);
        fn clear as "vkCmdClearAttachments"(P, u32, *const ClearAttachment, u32, *const ClearArea);
        fn bind_pipeline as "vkCmdBindPipeline"(P, u32, H);
        fn bind_sets as "vkCmdBindDescriptorSets"(P, u32, H, u32, u32, *const H, u32, *const u32);
        fn push as "vkCmdPushConstants"(P, H, u32, u32, u32, *const c_void);
        fn viewport as "vkCmdSetViewport"(P, u32, u32, *const Viewport);
        fn scissor as "vkCmdSetScissor"(P, u32, u32, *const Area);
        fn draw as "vkCmdDraw"(P, u32, u32, u32, u32);
    }
}
