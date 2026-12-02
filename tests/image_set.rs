//! Image-set acknowledgements on a real Bevy render device.
#![cfg(feature = "render")]

use bevy::{
    asset::Assets,
    image::Image,
    render::{
        render_asset::RenderAssets,
        render_resource::PollType,
        renderer::{RenderDevice, RenderQueue, initialize_renderer},
        settings::{Backends, WgpuSettings},
        texture::GpuImage,
    },
    tasks::block_on,
};
use std::time::Duration;
use unfolded_tabletop::image_set::Completion;

#[test]
#[ignore = "requires a Vulkan render device"]
fn acknowledges_only_submissions_sampled_with_every_image_present() {
    let resources = block_on(initialize_renderer(
        Backends::VULKAN,
        None,
        &WgpuSettings::default(),
    ));
    let (device, queue) = (&resources.0, &resources.1);
    eprintln!("Vulkan adapter: {}", resources.2.name);
    let assets = Assets::<Image>::default();
    let first = assets.reserve_handle();
    let second = assets.reserve_handle();
    let completion = Completion::new([first.id(), second.id()]);
    let reader = completion.clone();
    let mut images = RenderAssets::<GpuImage>::default();

    images.insert(first.id(), upload_image(device, queue));
    let partial = queue.submit([]);
    completion.observe(&images, queue);
    device
        .poll(PollType::Wait {
            submission_index: Some(partial),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    assert!(!reader.has_completed());
    assert!(!reader.is_current());

    images.insert(second.id(), upload_image(device, queue));
    let full = queue.submit([]);
    completion.observe(&images, queue);
    assert!(!reader.has_completed());
    assert!(!reader.is_current());

    let removed = images.remove(second.id()).unwrap();
    completion.observe(&images, queue);
    device
        .poll(PollType::Wait {
            submission_index: Some(full),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    assert!(reader.has_completed());
    assert!(!reader.is_current());

    images.insert(second.id(), removed);
    let restored = queue.submit([]);
    completion.observe(&images, queue);
    assert!(!reader.is_current());
    device
        .poll(PollType::Wait {
            submission_index: Some(restored),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    assert!(reader.is_current());
}

fn upload_image(device: &RenderDevice, queue: &RenderQueue) -> GpuImage {
    let image = Image::default();
    let texture = device.create_texture_with_data(
        queue,
        &image.texture_descriptor,
        image.data_order,
        image.data.as_deref().unwrap(),
    );
    GpuImage {
        texture_view: texture.create_view(&Default::default()),
        texture,
        sampler: device.create_sampler(&Default::default()),
        texture_descriptor: image.texture_descriptor,
        texture_view_descriptor: None,
        had_data: true,
    }
}
