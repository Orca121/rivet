//! Capture only the test process's Rebased window. Write width, height and BGRA pixels.
use std::{
    io::{self, Write},
    time::{Duration, Instant},
};
use windows::{
    core::{factory, Interface},
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
            RoInitialize, RO_INIT_MULTITHREADED,
        },
        UI::WindowsAndMessaging::{GetWindowTextW, GetWindowThreadProcessId},
    },
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let hwnd = HWND(args.next().ok_or("missing window")?.parse::<usize>()? as *mut _);
    let pid = args.next().ok_or("missing test PID")?.parse::<u32>()?;
    let mut owner = 0;
    let mut title = [0_u16; 128];
    // SAFETY: The output buffers live until both Win32 queries return.
    let len = unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        GetWindowTextW(hwnd, &mut title)
    };
    let title = String::from_utf16_lossy(&title[..len.max(0) as usize]);
    if owner == 0 || owner != pid || !matches!(title.as_str(), "Rivet" | "Rebased" | "Interface Preview") {
        return Err("The selected window does not belong to the test process".into());
    }

    // SAFETY: This thread owns the COM apartment and keeps all COM handles alive for the capture.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        if !GraphicsCaptureSession::IsSupported()? {
            return Err("This machine cannot capture a window".into());
        }
        let interop: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, _>()?;
        let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd)?;
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.ok_or("missing D3D11 device")?;
        let context = context.ok_or("missing D3D11 context")?;
        let dxgi: IDXGIDevice = device.cast()?;
        let capture_device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
        let pool =
            Direct3D11CaptureFramePool::CreateFreeThreaded(&capture_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, item.Size()?)?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        session.StartCapture()?;
        let start = Instant::now();
        let frame = loop {
            if let Ok(frame) = pool.TryGetNextFrame() {
                break frame;
            }
            if start.elapsed() > Duration::from_secs(4) {
                return Err("Timed out waiting for the window".into());
            }
            std::thread::sleep(Duration::from_millis(16));
        };
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let source: ID3D11Texture2D = access.GetInterface()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        source.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        let mut staging = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let texture = staging.ok_or("missing CPU texture")?;
        context.CopyResource(&texture, &source);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&texture, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let pitch = map.RowPitch as usize;
        let width = desc.Width as usize * 4;
        let mut output = io::BufWriter::new(io::stdout().lock());
        output.write_all(&desc.Width.to_le_bytes())?;
        output.write_all(&desc.Height.to_le_bytes())?;
        // SAFETY: D3D owns all height rows until Unmap. Skip the alignment bytes of each row.
        if map.pData.is_null() || width > pitch {
            return Err("Invalid texture stride".into());
        }
        for row in 0..desc.Height as usize {
            let pixels = std::slice::from_raw_parts(map.pData.cast::<u8>().add(row * pitch), width);
            output.write_all(pixels)?;
        }
        context.Unmap(&texture, 0);
        frame.Close()?;
        session.Close()?;
        pool.Close()?;
        output.flush()?;
    }
    Ok(())
}
