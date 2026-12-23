<img src="assets/icon.png" width="112" alt="">

# Karva Studio

**English** · [Türkçe](README.tr.md)

*Karva* comes from the English word "carve".

A fast, simple **3D file viewer and editor** for people who 3D print.
Open a model, check it, repair it, get it ready to print and send it to your slicer with one click.

![Preview: model info and print check](docs/images/en-preview.png)

## What is it for?

Karva Studio covers the steps between getting a model (downloaded, scanned or designed by you) and printing it. It is not a CAD program for drawing parts from scratch; it inspects, fixes and changes **models you already have**.

| You want to | In Karva Studio |
|---|---|
| See quickly what is in a file | Open it, or hover over it in Windows Explorer |
| Know whether it will print well | Open edges, flipped faces, thin walls and overhangs are shown |
| Fix a broken model or one with holes | Auto repair, fill holes, heal a bad area with a brush |
| Make a 3D scan printable | Scan to solid, close open ends, smooth with a brush |
| Complete a broken part | Rebuild break: from symmetry, from its surroundings or from your drawing |
| Print a model too big for your printer | Split to plate: parts with pins that fit together |
| Personalize a model | Text, SVG drawings, surface patterns, color, ready-made shapes |
| Fix a model with the wrong size | Measure two points and type the real length |

**Who is it for?** Hobbyists with a 3D printer, people who scan objects, teachers, and anyone repairing or replacing parts. Use in a business or for paid work [needs permission](#license).

## Download

Installers are on the [Releases](https://github.com/bytek3d/karva-studio/releases) page. For Windows there is an installer and a single `.exe` that needs no installation.

**Windows** is the main version.

> **macOS and Linux are experimental.** The packages pass automated tests but have not been tried on real computers yet. The macOS package is for Apple silicon (M1 and later) only and is not signed; on first launch you may have to allow it in System Settings → Privacy & Security. Hover preview is available on Windows only, folder thumbnails on Windows and Linux. If you see a problem, please [report it](https://github.com/bytek3d/karva-studio/issues).

## Quick start

1. Open a file with **Open**, or drop it on the window. The model is centered on the plate.
2. Check the info card on the right. If it does not say *Watertight*, choose **Edit → Mesh & repair → Auto repair**.
3. Pick a tool from the ribbon. Hover over a tool to see what it does, with a drawing.
4. Tools that change the model show a preview first: **Apply** keeps the result, **Cancel** leaves the model as it was.
5. Choose **Send to slicer**, or **Save As** to export.

## Features

### Viewing
- Ready-made views (3D, top, front, right, left, back, bottom), a view cube you can click and drag, triangle mesh view, smooth/flat shading, plate and axes, screenshots.
- Printer plate: draws the build volume of your printer; models that do not fit turn red.
- Layer slider: move through the model layer by layer, as in a slicer.
- Open edges can be shown in a color that contrasts with the model.
- Model info: size, triangle and vertex count, area, volume, number of parts, color, approximate filament weight.
- Print check: watertightness, open edges, non-manifold edges, flipped and degenerate triangles.
- Dark and light theme.
- English and Turkish interface: it follows the system language on first launch and remembers your choice if you change it.
- Updates: looks at the latest GitHub release on launch (can be turned off in Settings). The installed app downloads, verifies and installs the new version when you confirm; the portable exe and the .deb package open the release page.
- PC score: rates your processor, memory and graphics card out of 10 and tells you what model sizes to expect to work well.

### File manager preview
- **Windows:** thumbnails in Explorer and a 3D preview panel that opens when you hover over a file and can be rotated. The panel can open the file in Karva Studio or in your slicer.
- **Linux:** freedesktop thumbnailer (`karva-studio --thumbnail input output size`).
- **macOS:** a Quick Look extension is planned.
- Everything can be turned on or off in Settings, including which file types are covered.

### Editing
Tools are grouped in a ribbon with the tabs Home, Modeling, Mesh & repair and Paint. A tool with settings opens its own panel over the view.

![Simplifying only the area painted with the brush](docs/images/en-brush.png)

![Split to plate: the orange planes are the cuts](docs/images/en-split.png)

![Surface pattern](docs/images/en-pattern.png)

| Group | Tools |
|---|---|
| Auto repair | Welding, bad faces, orientation, holes and non-manifold edges; each step can be turned off. Can also keep the surface exactly as it is and close only the open ends |
| Heal bad area | Click or brush over a damaged spot and it is rebuilt to follow the slope around it. Finds defects and repairs them one by one or all at once; closes a single hole with a click |
| Rebuild break | Paint the broken surface: the missing piece is completed from the intact, symmetric side, from the flat faces around it or from your drawing |
| Split to plate | Splits a large model into parts that fit your printer, with optional pins or snaps. List of common printers plus custom sizes. The cuts are shown beforehand and can be dragged |
| Surface | Smooth, sharpen, simplify, subdivide. Works on the whole model or only where you move the brush |
| Remesh and solids | Remesh with even triangles, rebuild as one closed solid, thicken |
| Thin walls | Finds places thinner than you choose and thickens only those; limited to a brushed area if you like |
| Selection | Select with a brush, by area or by part; then heal, smooth, flatten, raise or sink, remesh, simplify, paint, delete or make a separate model |
| Scan to solid | Turns a point cloud into a closed body. Removes stray points, fills gaps, keeps colors |
| Place on plate | Lay flat on a chosen face, auto orient by goal (least support, strongest, smoothest surface, widest base, lowest or balanced), drop to plate, center |
| Print supports | Tree, pillar or wall supports built right on the model, shown live. Places are chosen automatically, by brush or by clicking; spacing, gap, tip, trunk, threshold angle and separate top and bottom interface layers are adjustable, and areas can be blocked. Supports can join the model or stay a separate model. They are saved and sent to the slicer with the model |
| Transform | Move, rotate, scale (mm, % and unit conversion), mirror |
| Measure | Distance, X/Y/Z difference and angle between two points, wall thickness with a single click. Type the real length and the model is scaled to match |
| Cut | Straight or tilted cutting plane, with capped sections. Keep one side or both |
| Connectors | Pins, separate pins, snaps or M2–M8 screw holes for cut parts; placed automatically or by clicking |
| Multiple models | Add models to the same plate, duplicate, arrange, split into parts, merge. Saved as separate objects in 3MF |
| Bodies | Fuse overlapping bodies, subtract one model from another, intersect |
| Join by faces | Brings two parts together at the faces you click, or fills the gap between them |
| Hollow | Hollows the model to a wall thickness, with an optional drain hole |
| Text and parts | Raised or engraved text and ready-made shapes that can follow the surface. They can be edited again later |
| SVG / drawing | Raises, engraves or adds a ready-made drawing or your own SVG as a separate model |
| Surface pattern | 65 patterns and 30 drawings (wood, leather, woven, geometric, stone and more) or your own SVG; on the whole model, one side, an area or a brushed spot |
| Shape | Drill holes, optionally with M2–M20 threads, push/pull flat faces, sculpting brush, clay, bend and twist |
| Inspect | Section view, overhangs that need support, thin walls |
| Color | Paint an area, brush, a whole part or everything. Colors are saved to 3MF, PLY, OBJ and OFF |
| Layers | Every operation is a layer you can turn off, delete or double-click to change its settings |
| Project file | `.3bc` keeps the model, layers and settings in one file so you can continue later |

You can undo up to 40 steps with Ctrl+Z / Ctrl+Y.

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Key | Action | Key | Action |
|---|---|---|---|
| V | Move | U | Smooth |
| R | Rotate | N | Select & edit |
| S | Scale | Q | Heal bad area |
| M | Mirror | O | Close one hole |
| L | Lay flat | A | Paint area |
| C | Cut | B | Paint brush |
| P | Push / pull | G | Paint part |
| D | Drill | X | Swap color |
| K | Sculpt | [ ] | Brush size |
| Z | Clay | Shift | Move in steps |
| T | Measure | Esc | Leave tool |
| H | Hollow | Ctrl+D | Duplicate |
| J | Add shape | Ctrl+A | Select all |
| I | Surface pattern | Delete | Delete model |
| Y | Text | Ctrl+O / Ctrl+S | Open / save |

</details>

### Assistant (AI)
- The star button in the top bar opens a chat: requests such as "make it 100 mm tall", "write ALI on the front" or "put a honeycomb pattern on the outside" are carried out with the program's own tools.
- It uses an agent already on your computer: Claude, Gemini CLI, Antigravity or Codex. No API key is needed; the agent runs with your own account and its usage counts there.
- Every change is previewed first and you approve it (this can be turned off). Changes are added as layers and can be undone.
- What you type, plus the model's name, dimensions and layers, is sent to the agent's service. The model file is not sent.

### Send to slicer
- Installed slicers are found automatically (Bambu Studio, OrcaSlicer, PrusaSlicer, Cura, Creality Print and others).
- An unchanged model is sent as the original file. An edited one is written to a temporary file: STL for a single model without color, 3MF for colored or multiple models.

## Supported formats

| Format | Read | Write | Color |
|---|---|---|---|
| STL (binary/ASCII) | ✔ | ✔ | — |
| OBJ | ✔ | ✔ | ✔ |
| PLY (binary/ASCII) | ✔ | ✔ | ✔ |
| OFF | ✔ | ✔ | ✔ |
| 3MF (including Bambu Studio / OrcaSlicer filament and paint colors) | ✔ | ✔ | ✔ |
| STEP / STP | ✔ | — | — |
| Point clouds: PLY, OBJ, XYZ, PTS, ASC, PCD | ✔ | — | ✔ |

## Building from source

The interface is built with **Tauri 2 + React + Three.js**. The geometry core and the file manager extension are **pure Rust**, with no C++ code.

### Requirements
- [Rust](https://rustup.rs) (stable) and [Node.js](https://nodejs.org) 20+
- Tauri 2 system dependencies: <https://v2.tauri.app/start/prerequisites/>
  - **Windows:** Visual Studio Build Tools (Desktop development with C++) and WebView2 (included in Windows 11)
  - **macOS:** Xcode Command Line Tools (`xcode-select --install`)
  - **Linux (Debian/Ubuntu):**
    ```bash
    sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
    ```

### Commands (the same on all three platforms)
```bash
npm install                 # interface dependencies
npm run tauri dev           # run in development mode
npm run tauri build         # packaged version (nsis, dmg/app, deb/AppImage)
npm run tauri build -- --no-bundle   # executable only
```

### Tests
```bash
cargo test -p mesh-core      # geometry core
cargo test -p karva-studio   # application back end
npm run build                # TypeScript check + interface build
```

## Project structure

```
karva-studio/
├─ crates/
│  ├─ mesh-core/        Geometry core in pure Rust
│  │  ├─ io/            Reading/writing STL, OBJ, PLY, OFF, 3MF
│  │  ├─ step/          STEP → triangle mesh (truck)
│  │  ├─ ops/           Editing operations: repair, cut, boolean, smooth, remesh, sculpt…
│  │  ├─ stats.rs       Print check and measurements
│  │  └─ render.rs      Software renderer (thumbnails and preview panel)
│  └─ shell-ext/        Windows Explorer thumbnail extension (COM DLL, Rust)
├─ src-tauri/           Tauri application
│  └─ src/
│     ├─ document.rs    Open document, saving, undo/redo
│     ├─ edit.rs        Editing commands
│     ├─ slicers.rs     Finding and opening installed slicers
│     └─ integration/   Explorer/Linux integration, hover preview agent
├─ src/                 React interface
│  ├─ components/       Panels and windows
│  └─ lib/              Three.js scene, command bridge, TR/EN texts
├─ docs/images/         README screenshots
└─ samples/             Synthetic test models
```

## Made by

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/bytek-dark.png">
  <img src="assets/bytek-light.png" height="48" alt="ByTEK 3D">
</picture>

Karva Studio is made and owned by **ByTEK** ([github.com/bytek3d](https://github.com/bytek3d)). © 2026 ByTEK

## License

[PolyForm Noncommercial 1.0.0](LICENSE). The source code is available and **noncommercial** use is free.

- **Allowed:** personal use, hobby, education and research; changing the code and sharing it under the same terms.
- **Needs permission:** selling the program or its code, or using it in a business or for paid work. For commercial permission, contact [ByTEK](https://github.com/bytek3d).

This summary is for information only; the [LICENSE](LICENSE) text is what applies. Third-party packages are distributed under their own licenses.
