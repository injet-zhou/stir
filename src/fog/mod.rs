mod blur;
use windows::{
    core::*,
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::WinRT::Composition::*,
    },
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

#[repr(C)]
struct Frame {
    size: [f32; 2],
    texel: [f32; 2],
    time: f32,
    amount: f32,
    style: f32,
    n: u32,
    bounds: [f32; 4],
    stroke: [[f32; 4]; 40],
}

#[derive(Default)]
pub struct Trail(Vec<([f32; 2], u64, bool)>);
impl Trail {
    pub fn push(&mut self, p: [f32; 2], now: u64, first: bool) {
        if !first
            && self
                .0
                .last()
                .is_some_and(|(v, _, _)| (p[0] - v[0]).hypot(p[1] - v[1]) < 6.)
        {
            return;
        }
        if self.0.len() >= 40 {
            self.0.remove(0);
        }
        self.0.push((p, now, first));
    }
}

// Keep both views alive for the lifetime of the swapchains. Flip-sequential
// D3D11 rotates buffer zero automatically and unbinds it after Present.
struct Layer {
    swap: IDXGISwapChain1,
    view: ID3D11RenderTargetView,
    brush: CompositionSurfaceBrush,
}
impl Layer {
    unsafe fn new(
        comp: &Compositor,
        device: &ID3D11Device,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
        let swap = factory.CreateSwapChainForComposition(
            device,
            &DXGI_SWAP_CHAIN_DESC1 {
                Width: width,
                Height: height,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            },
            None,
        )?;
        let back: ID3D11Texture2D = swap.GetBuffer(0)?;
        let mut view = None;
        device.CreateRenderTargetView(&back, None, Some(&mut view))?;
        let surface = comp
            .cast::<ICompositorInterop>()?
            .CreateCompositionSurfaceForSwapChain(&swap)?;
        let brush = comp.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::Fill)?;
        Ok(Self {
            swap,
            view: view.unwrap(),
            brush,
        })
    }
}

pub struct Fog {
    pub screen: Screen,
    pub trail: Trail,
    pub blur: bool,
    pub software: bool,
    target: DesktopWindowTarget,
    context: ID3D11DeviceContext,
    buffer: ID3D11Buffer,
    ink: Layer,
    mask: Layer,
    texel: [f32; 2],
}

impl Fog {
    pub unsafe fn new(hwnd: HWND, comp: &Compositor, screen: Screen) -> Result<Self> {
        let mut device = None;
        let mut context = None;
        let mut init = |kind| {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        let software = init(D3D_DRIVER_TYPE_HARDWARE).is_err();
        if software {
            init(D3D_DRIVER_TYPE_WARP)?;
        }
        let device = device.unwrap();
        let context = context.unwrap();
        let (w, h) = (screen.width as f32, screen.height as f32);
        let budget = if software { 480_000. } else { 2_640_000. };
        let scale = (budget / (w * h)).sqrt().min(1.);
        let (width, height) = ((w * scale).round() as u32, (h * scale).round() as u32);
        let ink = Layer::new(comp, &device, width, height)?;
        let mask = Layer::new(comp, &device, width, height)?;
        let mut vs = None;
        let mut ps = None;
        let mut buffer = None;
        device.CreateVertexShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")),
            None,
            Some(&mut vs),
        )?;
        device.CreatePixelShader(
            include_bytes!(concat!(env!("OUT_DIR"), "/ps.cso")),
            None,
            Some(&mut ps),
        )?;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: size_of::<Frame>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
            None,
            Some(&mut buffer),
        )?;
        context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        context.VSSetShader(vs.as_ref(), None);
        context.PSSetShader(ps.as_ref(), None);
        context.PSSetConstantBuffers(0, Some(std::slice::from_ref(&buffer)));
        context.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: width as f32,
            Height: height as f32,
            MaxDepth: 1.,
            ..Default::default()
        }]));
        let root = comp.CreateContainerVisual()?;
        let size = Vector2 { X: w, Y: h };
        root.SetSize(size)?;
        let backdrop = blur::backdrop(hwnd, comp, &mask.brush, screen.scale);
        let blur = backdrop.is_ok();
        if let Ok(brush) = backdrop {
            let base = comp.CreateSpriteVisual()?;
            base.SetSize(size)?;
            base.SetBrush(&brush)?;
            root.Children()?.InsertAtBottom(&base)?;
        }
        let top = comp.CreateSpriteVisual()?;
        top.SetSize(size)?;
        top.SetBrush(&ink.brush)?;
        root.Children()?.InsertAtTop(&top)?;
        let target = comp
            .cast::<ICompositorDesktopInterop>()?
            .CreateDesktopWindowTarget(hwnd, true)?;
        target.SetRoot(&root)?;
        Ok(Self {
            screen,
            context,
            target,
            ink,
            mask,
            blur,
            software,
            trail: Trail::default(),
            texel: [
                w / width as f32 / screen.scale,
                h / height as f32 / screen.scale,
            ],
            buffer: buffer.unwrap(),
        })
    }

    pub unsafe fn draw(&mut self, now: u64, seconds: f32, amount: f32, style: u8) -> Result<()> {
        self.trail.0.retain(|&(_, at, _)| now - at < 16_000);
        let mut frame = Frame {
            size: [
                self.screen.width as f32 / self.screen.scale,
                self.screen.height as f32 / self.screen.scale,
            ],
            texel: self.texel,
            time: seconds,
            amount,
            style: style as f32,
            n: self.trail.0.len() as u32,
            bounds: [f32::MAX, f32::MAX, 0., 0.],
            stroke: [[0.; 4]; 40],
        };
        for (dst, &(p, at, first)) in frame.stroke.iter_mut().zip(&self.trail.0) {
            *dst = [p[0], p[1], (now - at) as f32 / 1000., first as u8 as f32];
            for (i, v) in p.into_iter().enumerate() {
                frame.bounds[i] = frame.bounds[i].min(v - 54.);
                frame.bounds[i + 2] = frame.bounds[i + 2].max(v + 54.);
            }
        }
        self.context
            .UpdateSubresource(&self.buffer, 0, None, &frame as *const _ as _, 0, 0);
        self.context.OMSetRenderTargets(
            Some(&[Some(self.ink.view.clone()), Some(self.mask.view.clone())]),
            None,
        );
        self.context.Draw(3, 0);
        #[cfg(test)]
        if amount > 0.9 {
            self.check_pixels(&self.mask)?;
            self.check_pixels(&self.ink)?;
        }
        if self.blur {
            self.mask.swap.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        self.ink.swap.Present(0, DXGI_PRESENT(0)).ok()
    }
}

// Test only the two generated textures, before Present. Neither contains any
// desktop content. The compositor applies the host backdrop afterwards.
#[cfg(test)]
impl Fog {
    unsafe fn check_pixels(&self, layer: &Layer) -> Result<()> {
        let src: ID3D11Texture2D = layer.swap.GetBuffer(0)?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        src.GetDesc(&mut desc);
        let mut dst = None;
        let device = self.context.GetDevice()?;
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                BindFlags: 0,
                MiscFlags: 0,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as _,
                ..desc
            },
            None,
            Some(&mut dst),
        )?;
        let dst = dst.unwrap();
        self.context.CopyResource(&dst, &src);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        self.context
            .Map(&dst, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let alpha = |x: u32, y: u32| {
            *map.pData
                .cast::<u8>()
                .add((map.RowPitch * y + x * 4 + 3) as usize)
        };
        let (w, h) = (desc.Width, desc.Height);
        let middle = alpha(w / 2, h / 2);
        let swept = alpha(5, h / 2);
        let edge = alpha(w - 6, h / 2);
        let corner = alpha(4, 4);
        self.context.Unmap(&dst, 0);
        println!("generated alpha: center={middle} left={swept} right={edge} corner={corner}");
        assert_eq!(middle, 0);
        assert!(corner > 10 && edge > 10);
        if !self.trail.0.is_empty() {
            assert!(swept <= 2);
        } else {
            assert!(swept > 10);
        }
        Ok(())
    }
}

impl Drop for Fog {
    fn drop(&mut self) {
        let _ = self.target.Close();
    }
}
