use anyhow::{Context, Result};
use shadowcut_capture::{Display, GpuDevice};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_PRESENT, DXGI_PRESENT_ALLOW_TEARING, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

const WIDTH: i32 = 320;
const HEIGHT: i32 = 180;
const MARGIN: i32 = 40;

/// A small test window that never takes focus from the user.
pub struct TestWindow {
    window: HWND,
    swap_chain: IDXGISwapChain1,
    target: ID3D11RenderTargetView,
}

impl TestWindow {
    pub fn open(gpu: &GpuDevice, display: &Display) -> Result<Self> {
        let window = create_window(display)?;
        let swap_chain = create_swap_chain(gpu, window)?;
        let buffer: ID3D11Texture2D = unsafe { swap_chain.GetBuffer(0) }?;
        let mut target = None;
        unsafe {
            gpu.device
                .CreateRenderTargetView(&buffer, None, Some(&mut target))
        }?;
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        Ok(Self {
            window,
            swap_chain,
            target: target.context("the test window has no drawing surface")?,
        })
    }

    /// Fills the window with a dim color and shows it.
    pub fn show(&self, gpu: &GpuDevice, level: f32, wait_for_refresh: bool) -> Result<()> {
        pump_messages();
        let (interval, flags) = if wait_for_refresh {
            (1, DXGI_PRESENT(0))
        } else {
            (0, DXGI_PRESENT_ALLOW_TEARING)
        };
        unsafe {
            gpu.context
                .ClearRenderTargetView(&self.target, &[0.1, level, level + 0.1, 1.0]);
            self.swap_chain.Present(interval, flags).ok()?;
        }
        Ok(())
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // The window goes away with the process in any case.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

fn create_window(display: &Display) -> Result<HWND> {
    let class_name = w!("ShadowCutProbe");
    let instance = unsafe { GetModuleHandleW(None) }?.into();
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe { RegisterClassW(&class) };
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            class_name,
            w!("ShadowCut test"),
            WS_POPUP,
            display.x + MARGIN,
            display.y + MARGIN,
            WIDTH,
            HEIGHT,
            None,
            None,
            Some(instance),
            None,
        )
    }?;
    Ok(window)
}

fn create_swap_chain(gpu: &GpuDevice, window: HWND) -> Result<IDXGISwapChain1> {
    let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory1() }?;
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: WIDTH as u32,
        Height: HEIGHT as u32,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
        ..Default::default()
    };
    let swap_chain =
        unsafe { factory.CreateSwapChainForHwnd(&gpu.device, window, &desc, None, None) }?;
    Ok(swap_chain)
}

fn pump_messages() {
    let mut message = MSG::default();
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe { DispatchMessageW(&message) };
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
