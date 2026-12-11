# Saf3D

Saf3D is Safyre's 3D designer. You build a scene from simple shapes, give
them materials (chrome, glass, water, wood and more), light it, and render
it into a picture with a ray tracer: real mirror reflections, glass that
bends light, and sharp shadows. It follows Safyre's drop look: black and
white, with glass beads and pills. It never uses the network.

    cargo run
    saf3d --version

## Using it

Tools are beads down the edge. Hover one to see its name and key:

| Tool   | Key |
|--------|-----|
| Select | V   |
| Turn   | R   |
| Size   | S   |
| Add    | A   |
| Camera | C   |
| Sky    | K   |

The Add pill has Sphere, Cube, Cylinder, Cone, Torus, Pyramid, Disc, Square,
Ground, Water and Light. Right-click an object's bead for Duplicate, Rename,
Hide/Show, Edit material and Delete. The scene bead's pill has Back to
gallery, New, Rename, Render, Render size…, Save PNG…, Undo and Redo.

Scenes are kept for you automatically (2 seconds after your last change, and
when you close), one drop per scene in the gallery.

### Shortcuts

- Delete or Backspace: delete the selected object (nothing happens if
  nothing is selected)
- Ctrl+D: duplicate
- Ctrl+Z: undo; Ctrl+Shift+Z or Ctrl+Y: redo (at least 100 steps; undo
  history does not survive closing)
- Ctrl+R: render
- F: frame the selection in the view
- Esc: closes a pill first, then stops a running render, then leaves the
  render view, then puts the tool down

### Moving around the view

- Two-finger scroll on a touchpad, or right-drag: orbit
- Shift + two-finger scroll, or middle-drag: pan
- Ctrl + scroll: zoom toward the pointer
- A notched mouse wheel: zoom (a plain wheel has no two-finger scroll, so it
  zooms instead of orbiting)
- With "Look through camera" on, all of these move the render camera itself

### Rendering

Sizes go from 16 to 8192 pixels each way. Presets: 1920 x 1080 (default),
1280 x 720, 1080 x 1080 and 3840 x 2160. Quality is Draft (1 sample per
pixel), Good (4, default) or Best (16). The same scene, size and quality
always give the same picture. A first rough picture appears within a second
and sharpens as it goes.

## Stages

- Stage 1 (this one): first pictures. Shapes, materials, sky, camera,
  rendering, PNG saving, kept scenes.
- Stage 2: text, logos and picture objects, plus OBJ and glTF export.
- Stage 3: terrain.
- Stage 4: everything else.

MIT licensed.
