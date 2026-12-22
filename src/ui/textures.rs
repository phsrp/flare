//! App/file icons and images, loaded on background threads and turned into egui textures.
use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

pub enum Req {
    Shell(String, String, u32),
    Image(String, String, u32),
}

pub struct Textures {
    map: HashMap<String, Option<TextureHandle>>,
    sizes: HashMap<String, [usize; 2]>,
    tx: Sender<Req>,
    rx: Receiver<(String, Option<ColorImage>)>,
}

impl Textures {
    pub fn new(ctx: egui::Context) -> Textures {
        let (tx, req_rx) = channel::<Req>();
        let (done_tx, rx) = channel();
        let req_rx = Arc::new(Mutex::new(req_rx));
        for i in 0..3 {
            let req_rx = req_rx.clone();
            let done_tx = done_tx.clone();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name(format!("flare-icons-{i}"))
                .spawn(move || {
                    unsafe {
                        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
                    }
                    loop {
                        let r = { req_rx.lock().unwrap().recv() };
                        let Ok(r) = r else { break };
                        let (key, img) = match r {
                            Req::Shell(key, path, size) => (key, shell_icon(&path, size)),
                            Req::Image(key, path, max) => (key, load_image(&path, max)),
                        };
                        let _ = done_tx.send((key, img));
                        ctx.request_repaint();
                    }
                })
                .unwrap();
        }
        Textures { map: HashMap::new(), sizes: HashMap::new(), tx, rx }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.rx.try_recv() {
            let tex = img.map(|img| {
                self.sizes.insert(key.clone(), img.size());
                ctx.load_texture(&key, img, TextureOptions::LINEAR)
            });
            self.map.insert(key, tex);
        }
    }

    /// Shell icon for a file, folder, exe or shortcut. Files share one icon per extension.
    pub fn shell(&mut self, path: &str) -> Option<TextureId> {
        let lower = path.to_lowercase();
        let ext = lower.rsplit_once('.').map(|x| x.1).filter(|e| !e.contains('\\')).unwrap_or("");
        let key = if ext.is_empty() || matches!(ext, "exe" | "lnk" | "ico" | "url" | "appref-ms") || path.starts_with("shell:") { format!("shell:{lower}") } else { format!("ext:{ext}") };
        if let Some(t) = self.map.get(&key) {
            return t.as_ref().map(|t| t.id());
        }
        self.map.insert(key.clone(), None);
        let _ = self.tx.send(Req::Shell(key, path.to_string(), 64));
        None
    }

    pub fn image(&mut self, path: &str, max: u32) -> Option<(TextureId, [usize; 2])> {
        let key = format!("img:{max}:{path}");
        if let Some(t) = self.map.get(&key) {
            return t.as_ref().map(|t| (t.id(), self.sizes.get(&key).copied().unwrap_or([1, 1])));
        }
        self.map.insert(key.clone(), None);
        let _ = self.tx.send(Req::Image(key, path.to_string(), max));
        None
    }

    pub fn forget(&mut self, prefix: &str) {
        self.map.retain(|k, _| !k.starts_with(prefix));
    }

    /// A texture made directly from pixels (color emoji, screen captures).
    pub fn put(&mut self, ctx: &egui::Context, key: &str, img: ColorImage) -> TextureId {
        self.sizes.insert(key.to_string(), img.size());
        let t = ctx.load_texture(key, img, TextureOptions::LINEAR);
        let id = t.id();
        self.map.insert(key.to_string(), Some(t));
        id
    }
    /// Remember that a texture can't be made, so it isn't tried again every frame.
    pub fn mark_missing(&mut self, key: &str) {
        self.map.insert(key.to_string(), None);
    }
    pub fn get(&self, key: &str) -> Option<Option<TextureId>> {
        self.map.get(key).map(|t| t.as_ref().map(|t| t.id()))
    }
}

pub fn load_image(path: &str, max: u32) -> Option<ColorImage> {
    // Web pictures (album art) are downloaded on this loader thread.
    let img = if path.starts_with("https://") {
        let mut r = ureq::get(path).call().ok()?;
        let bytes = r.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec().ok()?;
        image::load_from_memory(&bytes).ok()?
    } else {
        image::open(path).ok()?
    };
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba))
}

pub fn shell_icon(path: &str, size: u32) -> Option<ColorImage> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::Shell::*;
    use windows::core::{HSTRING, Interface};
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let bmp = factory.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let img = hbitmap_rgba(bmp);
        let _ = DeleteObject(bmp.into());
        img
    }
}

pub unsafe fn hbitmap_rgba(bmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<ColorImage> {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 {
            return None;
        }
        let any_alpha = px.chunks_exact(4).any(|p| p[3] != 0);
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            if !any_alpha {
                p[3] = 255;
            }
        }
        Some(ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px))
    }
}
