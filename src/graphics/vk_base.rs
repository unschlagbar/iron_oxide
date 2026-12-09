#[cfg(debug_assertions)]
use pyronyx::ext::debug_utils::{self, DebugUtilsInstance};
use pyronyx::khr::{
    get_surface_capabilities2::GetSurfaceCapabilities2PhysicalDevice,
    surface::SurfacePhysicalDevice,
};
use pyronyx::raw_window_handle::{create_surface, get_required_extensions};
use pyronyx::{
    ext, khr,
    vk::{self},
};
#[cfg(debug_assertions)]
use std::ffi::c_void;
use std::ffi::{CStr, c_char};
use winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle},
    window::Window,
};

/// Which kind of GPU wins when several can present. `IRON_OXIDE_GPU=discrete`
/// or `=integrated` overrides it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum GpuPreference {
    /// On a hybrid machine usually the one the compositor imports buffers from,
    /// so presenting off it needs no cross-device copy.
    Integrated,
    Discrete,
}

pub struct DeviceConfig<'a> {
    pub gpu: GpuPreference,
    /// Device extensions beyond the swapchain. A GPU without all of them is skipped.
    pub extensions: &'a [&'a CStr],
    pub features: vk::PhysicalDeviceFeatures,
}

impl Default for DeviceConfig<'_> {
    fn default() -> Self {
        Self {
            gpu: GpuPreference::Integrated,
            extensions: &[],
            features: vk::PhysicalDeviceFeatures::default(),
        }
    }
}

/// What a present reports back about reaching the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentFeedback {
    /// Nothing; the swapchain's image queue throttles frames.
    None,
    /// `VK_KHR_present_id` and `VK_KHR_present_wait`: a present carries an
    /// id, and `wait_for_present` blocks until it is on screen.
    Wait,
    /// `VK_EXT_present_timing` with `VK_KHR_present_id2` and
    /// `VK_KHR_calibrated_timestamps`: when each present's first pixel went
    /// out, read afterwards without blocking. Swapchains are created for it.
    Timing,
}

pub struct VkBase {
    pub instance: vk::Instance,

    #[cfg(debug_assertions)]
    pub utils_messenger: vk::DebugUtilsMessengerEXT,

    pub physical_device: vk::PhysicalDevice,
    pub device: vk::Device,

    pub graphics_family: u32,
    pub present_family: u32,
    pub graphics_queue: vk::Queue,
    pub present_queue: vk::Queue,

    pub present_feedback: PresentFeedback,
}

impl VkBase {
    pub fn create(
        api_version: u32,
        app_name: &CStr,
        window: &Window,
        config: &DeviceConfig,
    ) -> (Self, vk::SurfaceKHR) {
        let display_handle = window.display_handle().unwrap().as_raw();
        let window_handle = window.window_handle().unwrap().as_raw();

        let (instance, surface_capabilities2) =
            Self::create_instance(display_handle, api_version, app_name);

        #[cfg(debug_assertions)]
        let create_info = vk::DebugUtilsMessengerCreateInfoEXT {
            message_severity: vk::DebugUtilsMessageSeverityFlagsEXT::Warning
                | vk::DebugUtilsMessageSeverityFlagsEXT::Error
                | vk::DebugUtilsMessageSeverityFlagsEXT::Verbose,
            message_type: vk::DebugUtilsMessageTypeFlagsEXT::General
                | vk::DebugUtilsMessageTypeFlagsEXT::Performance
                | vk::DebugUtilsMessageTypeFlagsEXT::Validation,
            pfn_user_callback: Some(debug_callback),
            ..Default::default()
        };

        #[cfg(debug_assertions)]
        let utils_messenger = instance
            .create_debug_utils_messenger(&create_info, None)
            .unwrap();

        let surface = create_surface(&instance, display_handle, window_handle).unwrap();

        let (physical_device, graphics_family, present_family) =
            select_physical_device(&instance, surface, config);

        let present_feedback = if api_version < vk::API_VERSION_1_1 {
            // The feature queries are core from Vulkan 1.1.
            PresentFeedback::None
        } else if surface_capabilities2 && supports_present_timing(physical_device, surface) {
            PresentFeedback::Timing
        } else if supports_present_wait(physical_device) {
            PresentFeedback::Wait
        } else {
            PresentFeedback::None
        };
        let device = Self::create_logical_device(
            &instance,
            physical_device,
            graphics_family,
            present_family,
            config,
            present_feedback,
        );

        let graphics_queue = unsafe { device.get_device_queue(graphics_family, 0) };
        let present_queue = unsafe { device.get_device_queue(present_family, 0) };

        (
            Self {
                instance,
                #[cfg(debug_assertions)]
                utils_messenger,
                physical_device,
                device,
                graphics_family,
                present_family,
                graphics_queue,
                present_queue,
                present_feedback,
            },
            surface,
        )
    }

    /// Also returns whether `VK_KHR_get_surface_capabilities2` is enabled,
    /// which present timing needs.
    fn create_instance(
        display_handle: RawDisplayHandle,
        api_version: u32,
        app_name: &CStr,
    ) -> (vk::Instance, bool) {
        let app_info = vk::ApplicationInfo {
            application_name: app_name.as_ptr(),
            application_version: vk::API_VERSION_1_0,
            engine_name: app_name.as_ptr(),
            engine_version: vk::API_VERSION_1_0,
            api_version,
            ..Default::default()
        };

        let mut extensions = Vec::with_capacity(4);
        extensions.extend_from_slice(&get_required_extensions(display_handle).unwrap());
        let surface_capabilities2 = vk::enumerate_instance_extension_properties(None)
            .unwrap_or_default()
            .iter()
            .any(|ext| {
                let name = unsafe { CStr::from_ptr(ext.extension_name.as_ptr()) };
                name == khr::get_surface_capabilities2::NAME
            });
        if surface_capabilities2 {
            extensions.push(khr::get_surface_capabilities2::NAME.as_ptr());
        }

        #[cfg(debug_assertions)]
        extensions.push(debug_utils::NAME.as_ptr());

        #[cfg(debug_assertions)]
        let layers: &[&CStr] = &[c"VK_LAYER_KHRONOS_validation"];
        #[cfg(not(debug_assertions))]
        let layers: &[&CStr] = &[];

        let supported_layers = vk::enumerate_instance_layer_properties().unwrap();

        // Layer filtering
        let active_layers: Vec<*const c_char> = layers
            .iter()
            .filter_map(|&layer_name| {
                if supported_layers.iter().any(|prop| {
                    let prop_name = unsafe { CStr::from_ptr(prop.layer_name.as_ptr()) };
                    prop_name == layer_name
                }) {
                    Some(layer_name.as_ptr())
                } else {
                    println!("Layer: {:?} not aviable", layer_name);
                    None
                }
            })
            .collect();

        let create_info = vk::InstanceCreateInfo {
            application_info: &app_info,
            enabled_layer_count: active_layers.len() as u32,
            enabled_extension_count: extensions.len() as u32,
            enabled_layer_names: active_layers.as_ptr(),
            enabled_extension_names: extensions.as_ptr(),
            ..Default::default()
        };

        #[cfg(debug_assertions)]
        let mut debug = vk::DebugUtilsMessengerCreateInfoEXT {
            message_severity: vk::DebugUtilsMessageSeverityFlagsEXT::Error
                | vk::DebugUtilsMessageSeverityFlagsEXT::Warning
                | vk::DebugUtilsMessageSeverityFlagsEXT::Verbose,
            message_type: vk::DebugUtilsMessageTypeFlagsEXT::General
                | vk::DebugUtilsMessageTypeFlagsEXT::Performance
                | vk::DebugUtilsMessageTypeFlagsEXT::Validation,
            pfn_user_callback: Some(debug_callback),
            ..Default::default()
        };

        #[cfg(debug_assertions)]
        let create_info = create_info.next(&mut debug);

        let instance = unsafe { vk::Instance::create(&create_info, None).unwrap() };
        (instance, surface_capabilities2)
    }

    fn create_logical_device(
        instance: &vk::Instance,
        physical_device: vk::PhysicalDevice,
        graphics_family: u32,
        present_family: u32,
        config: &DeviceConfig,
        present_feedback: PresentFeedback,
    ) -> vk::Device {
        let extensions: Vec<*const c_char> = [khr::swapchain::NAME]
            .iter()
            .chain(config.extensions)
            .chain(present_feedback_extensions(present_feedback))
            .map(|name| name.as_ptr())
            .collect();

        let queue_create_infos: &[_] = if graphics_family == present_family {
            &[vk::DeviceQueueCreateInfo {
                queue_family_index: graphics_family,
                queue_priorities: &0.0,
                queue_count: 1,
                ..Default::default()
            }]
        } else {
            &[
                vk::DeviceQueueCreateInfo {
                    queue_family_index: graphics_family,
                    queue_priorities: &0.0,
                    queue_count: 1,
                    ..Default::default()
                },
                vk::DeviceQueueCreateInfo {
                    queue_family_index: present_family,
                    queue_priorities: &0.0,
                    queue_count: 1,
                    ..Default::default()
                },
            ]
        };

        let create_info = vk::DeviceCreateInfo {
            enabled_extension_names: extensions.as_ptr(),
            enabled_extension_count: extensions.len() as u32,
            enabled_features: &config.features,
            queue_create_info_count: queue_create_infos.len() as u32,
            queue_create_infos: queue_create_infos.as_ptr(),
            ..Default::default()
        };
        let mut present_id_feature = vk::PhysicalDevicePresentIdFeaturesKHR {
            present_id: vk::TRUE,
            ..Default::default()
        };
        let mut present_wait_feature = vk::PhysicalDevicePresentWaitFeaturesKHR {
            present_wait: vk::TRUE,
            ..Default::default()
        };
        let mut present_id2_feature = vk::PhysicalDevicePresentId2FeaturesKHR {
            present_id2: vk::TRUE,
            ..Default::default()
        };
        let mut present_timing_feature = vk::PhysicalDevicePresentTimingFeaturesEXT {
            present_timing: vk::TRUE,
            ..Default::default()
        };
        let create_info = match present_feedback {
            PresentFeedback::None => create_info,
            PresentFeedback::Wait => create_info
                .next(&mut present_id_feature)
                .next(&mut present_wait_feature),
            PresentFeedback::Timing => create_info
                .next(&mut present_id2_feature)
                .next(&mut present_timing_feature),
        };

        unsafe {
            physical_device
                .create_device(&create_info, None, instance)
                .unwrap()
        }
    }

    pub fn destroy(&mut self) {
        self.device.destroy(None);
        #[cfg(debug_assertions)]
        self.instance
            .destroy_debug_utils_messenger(self.utils_messenger, None);
        self.instance.destroy(None)
    }
}

fn select_physical_device(
    instance: &vk::Instance,
    surface: vk::SurfaceKHR,
    config: &DeviceConfig,
) -> (vk::PhysicalDevice, u32, u32) {
    let devices = unsafe { instance.enumerate_physical_devices() }
        .expect("Bro how do you see this without a GPU?");

    let prefer_discrete = match std::env::var("IRON_OXIDE_GPU").as_deref() {
        Ok("discrete") => true,
        Ok("integrated") => false,
        _ => config.gpu == GpuPreference::Discrete,
    };

    let mut candidates: Vec<_> = devices
        .into_iter()
        .filter_map(|device| {
            if !supports_extensions(device, config.extensions) {
                return None;
            }
            let (gf, pf) = find_queue_families(device, surface)?;
            let props = device.get_properties();
            let score = match props.device_type {
                vk::PhysicalDeviceType::DiscreteGpu if prefer_discrete => 3,
                vk::PhysicalDeviceType::IntegratedGpu if prefer_discrete => 2,
                vk::PhysicalDeviceType::DiscreteGpu => 2,
                vk::PhysicalDeviceType::IntegratedGpu => 3,
                _ => 1,
            };
            Some((device, gf, pf, score))
        })
        .collect();

    candidates.sort_by_key(|c| std::cmp::Reverse(c.3));

    candidates
        .first()
        .map(|&(pd, gf, pf, _)| (pd, gf, pf))
        .expect("No suitable GPU!")
}

fn present_feedback_extensions(feedback: PresentFeedback) -> &'static [&'static CStr] {
    match feedback {
        PresentFeedback::None => &[],
        PresentFeedback::Wait => &[khr::present_id::NAME, khr::present_wait::NAME],
        PresentFeedback::Timing => &[
            khr::present_id2::NAME,
            ext::present_timing::NAME,
            khr::calibrated_timestamps::NAME,
        ],
    }
}

/// Whether the device has present timing with its features, and the surface
/// reports when a present's first pixel goes out.
fn supports_present_timing(device: vk::PhysicalDevice, surface: vk::SurfaceKHR) -> bool {
    if !supports_extensions(device, present_feedback_extensions(PresentFeedback::Timing)) {
        return false;
    }
    let mut present_id2 = vk::PhysicalDevicePresentId2FeaturesKHR::default();
    let mut present_timing = vk::PhysicalDevicePresentTimingFeaturesEXT::default();
    let mut features = vk::PhysicalDeviceFeatures2::default()
        .next(&mut present_id2)
        .next(&mut present_timing);
    device.get_features2(&mut features);
    if present_id2.present_id2 != vk::TRUE || present_timing.present_timing != vk::TRUE {
        return false;
    }

    let surface_info = vk::PhysicalDeviceSurfaceInfo2KHR {
        surface,
        ..Default::default()
    };
    let mut timing = vk::PresentTimingSurfaceCapabilitiesEXT::default();
    let mut capabilities = vk::SurfaceCapabilities2KHR::default().next(&mut timing);
    device
        .get_surface_capabilities2(&surface_info, &mut capabilities)
        .is_ok()
        && timing.present_timing_supported == vk::TRUE
        && timing
            .present_stage_queries
            .contains(vk::PresentStageFlagsEXT::ImageFirstPixelOut)
}

/// Whether the device has `VK_KHR_present_id` and `VK_KHR_present_wait`
/// with their features. Optional: about half of Windows devices lack them.
fn supports_present_wait(device: vk::PhysicalDevice) -> bool {
    if !supports_extensions(device, present_feedback_extensions(PresentFeedback::Wait)) {
        return false;
    }
    let mut present_id = vk::PhysicalDevicePresentIdFeaturesKHR::default();
    let mut present_wait = vk::PhysicalDevicePresentWaitFeaturesKHR::default();
    let mut features = vk::PhysicalDeviceFeatures2::default()
        .next(&mut present_id)
        .next(&mut present_wait);
    device.get_features2(&mut features);
    present_id.present_id == vk::TRUE && present_wait.present_wait == vk::TRUE
}

fn supports_extensions(device: vk::PhysicalDevice, wanted: &[&CStr]) -> bool {
    let available = device
        .enumerate_device_extension_properties(None)
        .unwrap_or_default();
    wanted.iter().all(|&name| {
        available
            .iter()
            .any(|ext| unsafe { CStr::from_ptr(ext.extension_name.as_ptr()) } == name)
    })
}

fn find_queue_families(
    physical_device: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
) -> Option<(u32, u32)> {
    let families = physical_device.get_queue_family_properties();

    let mut graphics = None;
    let mut present = None;

    for (i, family) in families.iter().enumerate() {
        if family.queue_flags.contains(vk::QueueFlags::Graphics) {
            graphics = Some(i as u32);
        }

        if physical_device
            .get_surface_support(i as u32, surface)
            .unwrap_or(false)
        {
            present = Some(i as u32);
        }

        if graphics.is_some() && present.is_some() {
            break;
        }
    }

    match (graphics, present) {
        (Some(g), Some(p)) => Some((g, p)),
        _ => None,
    }
}

#[cfg(debug_assertions)]
extern "system" fn debug_callback(
    message_severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    message_type: vk::DebugUtilsMessageTypeFlagsEXT,
    callback_data: *const vk::DebugUtilsMessengerCallbackDataEXT,
    _user_data: *mut c_void,
) -> u32 {
    let message = unsafe { CStr::from_ptr((*callback_data).message) };
    let severity = format!("{:?}", message_severity).to_lowercase();
    let ty = format!("{:?}", message_type).to_lowercase();
    println!("[Debug][{}][{}] {:?}", severity, ty, message);
    0
}
