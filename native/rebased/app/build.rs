use std::{env, fs, path::PathBuf, process::Command};

fn embed_icons(out: &std::path::Path) {
    println!("cargo:rerun-if-changed=assets/icons");
    let mut icons = fs::read_dir("assets/icons")
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".svg"))
        .collect::<Vec<_>>();
    icons.sort();
    let mut source = String::from("&[\n");
    for name in icons {
        assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.@".contains(&b)));
        source.push_str(&format!(
            r#"("icons/{name}", include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icons/{name}")) as &[u8]),
"#
        ));
    }
    source.push(']');
    fs::write(out.join("assets.rs"), source).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.svg");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    embed_icons(&out);
    let tree = resvg::usvg::Tree::from_data(include_bytes!("assets/logo.svg"), &Default::default()).unwrap();
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut images = Vec::new();
    for side in sizes {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side).unwrap();
        let scale = side as f32 / tree.size().width();
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        let png = pixmap.encode_png().unwrap();
        if side == 256 {
            fs::write(out.join("logo.png"), &png).unwrap();
        }
        let offset = 6 + 16 * sizes.len() + images.len();
        ico.extend([side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend((offset as u32).to_le_bytes());
        images.extend(png);
    }
    ico.extend(images);
    fs::write(out.join("rebased.ico"), ico).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    fs::write(out.join("icon.rc"), "1 ICON \"rebased.ico\"\n").unwrap();
    let mut compiler = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        let mut rc = Command::new("rc.exe");
        rc.args(["/nologo", "/foicon.res", "icon.rc"]);
        rc
    } else {
        let mut rc = Command::new("windres");
        rc.args(["icon.rc", "-O", "coff", "-o", "icon.res"]);
        rc
    };
    assert!(compiler.current_dir(&out).status().expect("Windows resource compiler").success());
    println!("cargo:rustc-link-arg-bin=rebased-app={}", out.join("icon.res").display());
}
