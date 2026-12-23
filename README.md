<img src="assets/icon.png" width="112" alt="">

# Karva Studio

**English** · [Türkçe](README.tr.md)

*Karva* comes from the English word "carve".

A fast, simple **3D file viewer and editor** for people who 3D print.
Open a model, check it, repair it, get it ready to print and send it to your slicer with one click.

![Changing the diameter of one hole](docs/images/en-diameter.png)

## What is it for?

Karva Studio covers the steps between getting a model (downloaded, scanned or designed by you) and printing it. It is not a CAD program for drawing parts from scratch; it inspects, fixes and changes **models you already have**.

| You want to | In Karva Studio |
|---|---|
| See quickly what is in a file | Open it, or hover over it in Windows Explorer |
| Find every 3D model on your computer | The **Explore** tab scans your drives and lists the models with pictures |
| Know whether it will print well | **Ready to print?** checks six things and offers *Show* or *Fix* for each problem |
| Fix a broken model or one with holes | Auto repair, fill holes, heal a bad area with a brush |
| Make a 3D scan printable | Scan to solid, close open ends, smooth with a brush |
| Complete a broken part | Rebuild break: from symmetry, from its surroundings or from your drawing |
| Print a model too big for your printer | Split to plate: parts with pins that fit together |
| Personalize a model | Text, SVG drawings, surface patterns, color, ready-made shapes |
| Fix a model with the wrong size | Measure two points and type the real length |
| Fix one hole that is too tight | Click the hole and type its new diameter; the rest of the model stays the same |
| Thread a hole that is already there | Click the hole with *Drill hole*: its centre is found for you; choose M10 or a custom size such as M15 |
| Change a wall, slot or height | Click the face and type the new size; only that spot moves |

**Who is it for?** Hobbyists with a 3D printer, people who scan objects, teachers, and anyone repairing or replacing parts. Use in a business or for paid work [needs permission](#license).

## Download

Installers are on the [Releases](https://github.com/bytek3d/karva-studio/releases) page. For Windows there is an installer and a single `.exe` that needs no installation.

**Windows** is the main version.

> **Linux is experimental.** The package passes automated tests but has not been tried on a real computer yet. **There is no macOS package for now**; on a Mac you can [build it from source](#building-from-source). Hover preview is available on Windows only, folder thumbnails on Windows and Linux. If you see a problem, please [report it](https://github.com/bytek3d/karva-studio/issues).

## Quick start

1. Open a file with **Open**, or drop it on the window. The model is centered on the plate.
2. Check the info card on the right. If it does not say *Watertight*, choose **Edit → Mesh & repair → Auto repair**.
3. Pick a tool from the ribbon. Hover over a tool to see what it does, with a drawing.
4. Tools that change the model show a preview first: **Apply** keeps the result, **Cancel** leaves the model as it was.
5. Choose **Send to slicer**, or **Save As** to export.

## Features

### Explore
See the 3D models on your computer in one place.

![Explore: the models on this computer with their pictures](docs/images/en-explore.png)

- Once you turn it on, all drives are scanned and the models are listed with a thumbnail, name and folder. Windows, program and hidden folders are skipped.
- Search by name or folder; filter by type, size, modified, created or last accessed date; six ways to sort; picture or row view.
- Copies of the same file appear once: contents are compared, not names. Select one to see every location; open it from there, show it in its folder or delete it. The newest copy is on top and the oldest is marked.
- "Open in slicer" sends a file straight to your slicer without opening it here. The right-click menu has open, slicer, information, delete and more.
- Rotate models with the mouse in the list and in the preview on the right; in the preview the wheel zooms and the right button pans.
- Delete files: you are asked first, and the file goes to the recycle bin.
- Live updates (Windows): files that are added, moved or deleted show up within seconds. USB and network drives are updated by scanning, at an interval you choose.
- Folder tree, favorites and recently opened. The size, triangle count and dates of the selected model are on the right.
- Exclude folders you do not want, hide single files, or add extra folders such as a network drive. All of this is in Explore settings, where you can also clear the cache and scan again.
- Explore is off until you turn it on. The list and pictures stay on your computer and are deleted when you turn it off.

### Viewing
- Ready-made views (3D, top, front, right, left, back, bottom), a view cube (click a face, edge or corner, drag it, turn it with the arrows, go back with the home button), triangle mesh view, smooth/flat shading, plate and axes, screenshots.
- Mouse: left button rotates, middle and right buttons pan, the wheel zooms. In the editor, dragging a model moves it on the plate.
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
See what is inside a 3D file without opening any program.

![Hover preview in Windows Explorer](docs/images/en-explorer.png)

1. Rest the mouse on a 3D file in Explorer or on the desktop. After about half a second the panel opens next to the pointer.
2. The panel shows the model, file type and size, triangle count, dimensions in mm and the modified date.
3. Move the mouse onto the panel to look around: drag to rotate, right-drag to pan, wheel to zoom.
4. Open the file in Karva Studio, or straight in your slicer; the arrow lists the other slicers on your computer.
5. Move the mouse away and the panel closes. A small helper in the system tray does this work; you can pause it there.

In the large icon views, files show a picture of the model, with its colors when it has any:

![Thumbnails drawn by Karva Studio](docs/images/thumbnails.png)

Double-clicking opens the full view, with the model details and print check on the right:

![Full view: model details and print check](docs/images/en-preview.png)

- **Windows:** both the hover panel and the thumbnails.
- **Linux:** freedesktop thumbnailer (`karva-studio --thumbnail input output size`).
- **macOS:** a Quick Look extension is planned.
- Everything can be turned on or off in Settings, including which file types are covered.

### Editing
Tools are grouped in a ribbon with the tabs Home, Modeling, Mesh & repair and Paint. A tool with settings opens its own panel over the view.

![Ready to print? Six checks, each with Show or Fix](docs/images/en-check.png)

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
| Measure | Distance, X/Y/Z difference and angle between two points; wall thickness, or the diameter of a hole or shaft, with a single click. Type the real length and the model is scaled to match |
| Cut | Straight or tilted cutting plane, with capped sections. Keep one side or both |
| Connectors | Pins, separate pins, snaps or M2–M8 screw holes for cut parts; placed automatically or by clicking |
| Multiple models | Add models to the same plate, hide or show each one with its eye button, duplicate, arrange, split into parts, merge. Saved as separate objects in 3MF |
| Bodies | Fuse overlapping bodies, subtract one model from another, intersect |
| Join by faces | Brings two parts together at the faces you click, or fills the gap between them |
| Hollow | Hollows the model to a wall thickness, with an optional drain hole |
| Text and parts | Raised or engraved text and ready-made shapes that can follow the surface. They can be edited again later |
| SVG / drawing | Raises, engraves or adds a ready-made drawing or your own SVG as a separate model |
| Surface pattern | 65 patterns and 30 drawings (wood, leather, woven, geometric, stone and more) or your own SVG; on the whole model, one side, an area or a brushed spot |
| Shape | Change a single dimension (hole or shaft diameter, wall thickness, slot width, height, hole position) without touching the rest, drill holes (several at once), optionally with M2–M30 or custom-size threads and from the centre of an existing hole (which can be filled first), push/pull flat faces, sculpting brush, clay, bend and twist |
| Inspect | Ready to print? (closed body, wall thickness, overhangs, plate fit, plate contact, loose parts), section view, overhangs that need support, thin walls |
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

**Snap to centre:** the hole, part, text, drawing and measuring tools find the centre of a hole, a rectangular pocket or a flat face by themselves; you can turn this off in the panel.

**Asks before deleting:** deleting a model, a layer or the cache needs your confirmation.

</details>

### Assistant (AI)
- The star button in the top bar opens a chat: requests such as "make it 100 mm tall", "write ALI on the front" or "put a honeycomb pattern on the outside", "make the 8 mm hole 10 mm" or "is this ready to print?" are carried out with the program's own tools.
- It uses an agent already on your computer: Claude, Gemini CLI, Antigravity or Codex. No API key is needed; the agent runs with your own account and its usage counts there.
- Every change is previewed first and you approve it (this can be turned off). Changes are added as layers and can be undone.
- What you type, plus the model's name, dimensions (including holes and print-check results when needed) and layers, is sent to the agent's service. The model file is not sent. If you ask it to search Explore, the names of the files found and of their folders are sent, never the full path.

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
| STEP / STP | ✔ (each body becomes a separate model) | — | — |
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
