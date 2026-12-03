//! Render scale (`Settings::render_scale`): in a game the 3D view is drawn at a fraction of the window's resolution
//! and stretched over the window, so a weak GPU shades fewer pixels (its cost is mostly per pixel). The interface stays
//! sharp: egui lives on its own camera (`UiCamera`) that always draws at the window's full size, on top.
//!
//! How: with a game running, the main camera gets an image of `scale x window` as its render
//! target (`render_scale_sync`), and `render_scale_paint` draws that image over the whole window as the bottom egui
//! layer, with linear filtering. Outside a game the main camera draws to the window.
//! The HUD does its own projection from the window size, so the lower resolution changes nothing for picking and icons.
use super::in_game;
use super::terrain::MainCamera;
use crate::settings::Settings;
use bevy::camera::RenderTarget;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::PrimaryWindow;
use bevy_egui::{egui, EguiContexts, EguiTextureHandle, EguiUserTextures, PrimaryEguiContext};

/// Range of `Settings::render_scale`.
pub const RENDER_SCALE: (f32, f32) = (0.4, 1.0);

/// The camera that carries egui: draws after the main camera, straight onto the window, clears nothing.
#[derive(Component)]
pub struct UiCamera;

/// The render target image while the scale is in use.
#[derive(Resource, Default)]
pub struct ScaledView {
    image: Option<Handle<Image>>,
    tex: Option<egui::TextureId>,
    pub size: UVec2,
}

/// Spawns the interface camera (startup). `EguiGlobalSettings::auto_create_primary_context` is off, so the egui context
/// goes here and not on the first camera that happens to exist.
pub fn spawn_ui_camera(mut commands: Commands) {
    commands.spawn((Camera2d, Camera { order: 100, clear_color: ClearColorConfig::None, ..default() }, PrimaryEguiContext, UiCamera));
}

/// The scale in use: whenever a game is shown, 100% included. At 100% the 3D camera used to draw straight onto the
/// window, sharing it with the interface camera; on a GeForce GT 730 (Windows, every backend) that showed nothing
/// but the interface, while every scale below 100% (3D into an image) was fine. One full-size blit is cheap.
pub fn wanted(settings: &Settings, in_game: bool) -> Option<f32> {
    let s = settings.render_scale.clamp(RENDER_SCALE.0, RENDER_SCALE.1);
    in_game.then_some(s)
}

#[allow(clippy::too_many_arguments)]
pub fn render_scale_sync(
    settings: Res<Settings>,
    windows: Query<&Window, With<PrimaryWindow>>,
    game: Option<Res<crate::sim::Game>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<ScaledView>,
    mut textures: ResMut<EguiUserTextures>,
    mut commands: Commands,
    cameras: Query<(Entity, &RenderTarget), With<MainCamera>>,
) {
    let want = wanted(&settings, game.is_some());
    let Some((scale, window)) = want.zip(windows.iter().next()) else {
        if let Some(h) = state.image.take() {
            // Back to the window.
            for (e, _) in &cameras {
                commands.entity(e).insert(RenderTarget::default());
            }
            textures.remove_image(h.id());
            images.remove(h.id());
            state.tex = None;
            state.size = UVec2::ZERO;
        }
        return;
    };
    let size = UVec2::new((window.physical_width() as f32 * scale).round() as u32, (window.physical_height() as f32 * scale).round() as u32).max(UVec2::splat(64));
    if state.size != size {
        // A new window size: a new image (the camera is pointed at it below).
        if let Some(old) = state.image.take() {
            textures.remove_image(old.id());
            images.remove(old.id());
        }
    }
    if state.image.is_none() {
        let mut image = Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None);
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { mag_filter: ImageFilterMode::Linear, min_filter: ImageFilterMode::Linear, ..default() });
        let h = images.add(image);
        state.tex = Some(textures.add_image(EguiTextureHandle::Strong(h.clone())));
        state.image = Some(h);
        state.size = size;
    }
    if let Some(h) = &state.image {
        for (e, t) in &cameras {
            let already = matches!(t, RenderTarget::Image(i) if i.handle == *h);
            if !already {
                commands.entity(e).insert(RenderTarget::Image(h.clone().into()));
            }
        }
    }
}

/// Draws the scaled 3D view over the window: the bottom layer, under every panel and the HUD.
pub fn render_scale_paint(state: Res<ScaledView>, mut contexts: EguiContexts) -> Result {
    let (Some(_), Some(tex)) = (&state.image, state.tex) else { return Ok(()) };
    let ctx = contexts.ctx_mut()?;
    ctx.layer_painter(egui::LayerId::background()).image(tex, ctx.content_rect(), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    Ok(())
}

pub fn plugin(app: &mut App) {
    app.init_resource::<ScaledView>()
        .add_systems(Startup, spawn_ui_camera)
        .add_systems(Update, render_scale_sync)
        .add_systems(bevy_egui::EguiPrimaryContextPass, render_scale_paint.before(super::hud::ui_system).run_if(in_game));
}
