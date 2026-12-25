use std::ffi::c_void;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use shadowcut_capture::{Display, GpuDevice};
use shadowcut_platform::ShaderCode;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BUFFER_DESC, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Buffer, ID3D11PixelShader, ID3D11RenderTargetView,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::s;

use crate::helper::{Helper, report_ready};
use crate::window::TestWindow;

const WIDTH: u32 = 2560;
const HEIGHT: u32 = 1440;
/// A typical frame rate for a demanding game that is limited by the GPU.
const TARGET_FPS: f64 = 160.0;
const REPORT_INTERVAL: Duration = Duration::from_millis(250);
/// The load ends by itself after this time, even if the test crashed.
const LONGEST_TEST: Duration = Duration::from_secs(180);

const SHADER: &str = "
cbuffer Load : register(b0) { uint steps; float time; float2 unused; };
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 corner = float2((id << 1) & 2, id & 2);
    // Clockwise on screen, because the GPU discards triangles facing away.
    return float4(corner.x * 2 - 1, 1 - corner.y * 2, 0, 1);
}
float4 ps(float4 position : SV_Position) : SV_Target {
    float3 value = float3(position.xy * 0.001, time);
    [loop] for (uint i = 0; i < steps; i++) value = sin(value.yzx * 1.7 + value);
    return float4(value, 1);
}";

#[repr(C)]
struct Constants {
    steps: u32,
    time: f32,
    unused: [f32; 2],
}

/// Keeps the GPU fully busy like a game without a frame limit, and prints the
/// frame rate four times per second.
pub fn run(display: &Display) -> Result<()> {
    let gpu = GpuDevice::for_display(display)?;
    let window = TestWindow::open(&gpu, display)?;
    let scene = Scene::new(&gpu)?;
    let started = Instant::now();
    let mut steps = 40;
    for _ in 0..3 {
        let fps = measure(&gpu, &window, &scene, steps, started)?;
        steps = ((f64::from(steps) * fps / TARGET_FPS) as u32).clamp(1, 100_000);
    }
    let fps = measure(&gpu, &window, &scene, steps, started)?;
    ensure!(
        (TARGET_FPS / 2.0..TARGET_FPS * 2.0).contains(&fps),
        "the load runs at {fps:.0} FPS, which is not like a real game"
    );
    report_ready();
    while started.elapsed() < LONGEST_TEST {
        println!("{:.2}", measure(&gpu, &window, &scene, steps, started)?);
    }
    Ok(())
}

/// Runs the load from a separate process until dropped.
pub fn spawn(display_index: u32) -> Result<Helper> {
    Helper::spawn(&["load", &display_index.to_string()])
}

fn measure(
    gpu: &GpuDevice,
    window: &TestWindow,
    scene: &Scene,
    steps: u32,
    started: Instant,
) -> Result<f64> {
    let begin = Instant::now();
    let mut frames = 0u32;
    while begin.elapsed() < REPORT_INTERVAL {
        let time = started.elapsed().as_secs_f32();
        scene.draw(gpu, steps, time);
        window.show(gpu, 0.3 + 0.1 * (time * 2.0).sin(), false)?;
        frames += 1;
    }
    Ok(f64::from(frames) / begin.elapsed().as_secs_f64())
}

struct Scene {
    target: ID3D11RenderTargetView,
    vertex_shader: ID3D11VertexShader,
    pixel_shader: ID3D11PixelShader,
    constants: ID3D11Buffer,
}

impl Scene {
    fn new(gpu: &GpuDevice) -> Result<Self> {
        let device = &gpu.device;
        let texture_desc = D3D11_TEXTURE2D_DESC {
            Width: WIDTH,
            Height: HEIGHT,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let buffer_desc = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<Constants>() as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            ..Default::default()
        };
        let vertex_code = ShaderCode::compile(SHADER, s!("vs"), s!("vs_5_0"))?;
        let pixel_code = ShaderCode::compile(SHADER, s!("ps"), s!("ps_5_0"))?;
        let (mut texture, mut target, mut constants) = (None, None, None);
        let (mut vertex_shader, mut pixel_shader) = (None, None);
        unsafe {
            device.CreateTexture2D(&texture_desc, None, Some(&mut texture))?;
            let texture = texture.context("no drawing surface")?;
            device.CreateRenderTargetView(&texture, None, Some(&mut target))?;
            device.CreateBuffer(&buffer_desc, None, Some(&mut constants))?;
            device.CreateVertexShader(vertex_code.bytes(), None, Some(&mut vertex_shader))?;
            device.CreatePixelShader(pixel_code.bytes(), None, Some(&mut pixel_shader))?;
        }
        Ok(Self {
            target: target.context("no drawing surface")?,
            vertex_shader: vertex_shader.context("no vertex shader")?,
            pixel_shader: pixel_shader.context("no pixel shader")?,
            constants: constants.context("no shader constants")?,
        })
    }

    fn draw(&self, gpu: &GpuDevice, steps: u32, time: f32) {
        let constants = Constants {
            steps,
            time,
            unused: [0.0; 2],
        };
        let viewport = D3D11_VIEWPORT {
            Width: WIDTH as f32,
            Height: HEIGHT as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let context = &gpu.context;
        unsafe {
            context.UpdateSubresource(
                &self.constants,
                0,
                None,
                (&raw const constants).cast::<c_void>(),
                0,
                0,
            );
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.vertex_shader, None);
            context.PSSetShader(&self.pixel_shader, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            context.RSSetViewports(Some(&[viewport]));
            context.OMSetRenderTargets(Some(&[Some(self.target.clone())]), None);
            context.Draw(3, 0);
        }
    }
}
