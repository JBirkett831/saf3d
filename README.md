# Saf3D

Saf3D is Safyre's 3D designer. You build a scene from simple shapes, solid
3D text, logos and pictures, give them materials (chrome, glass, water, wood
and more), light it, and render it into a picture with a ray tracer: real
mirror reflections, glass that bends light, and sharp shadows. Models can
be exported for other 3D apps. It follows Safyre's drop look: black and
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
Ground, Water, Light, Text, Logo… and Picture…. Right-click an object's bead
for Duplicate, Rename, Hide/Show, Edit material, Export… and Delete. The
scene bead's pill has Back to gallery, New, Rename, Render, Render size…,
Save PNG…, Export model…, Undo and Redo.

Scenes are kept for you automatically (2 seconds after your last change, and
when you close), one drop per scene in the gallery.

### Text

Add, then Text, puts a gold word on the ground in front of you. Its pill
has:

- **Text:** click it and type. Shift+Enter starts a new line, Enter is
  done, Esc puts the old words back. All the typing is one undo step. Up to
  1000 characters; text can't be empty.
- **Font:** any installed font. The list has a search line: type a few
  letters ("ser" finds the serif fonts), Enter takes the first match.
  Bold and Italic sit under it.
- **Depth:** how thick the letters are.
- **Front bevel and Back bevel:** Flat, Round, Chisel or Step, each with
  its own size, so letters can have a rounded face and a flat back.
- **Letter spacing**, and for more than one line, **Line spacing** and
  **Align** (Left, Center or Right).

Text is a real solid: chrome text reflects the sky, glass text bends the
light, and it casts shadows like any shape. If a scene names a font that
isn't installed, Saf3D says which font it uses instead.

### Logos

Add, then Logo…, opens an SVG file and makes its filled shapes solid, with
the same Depth and bevel settings as text. Holes stay holes. Lines (strokes)
in the SVG are left out, and Saf3D says so. A new logo is chrome.

### Pictures

Add, then Picture…, puts a PNG, JPEG or SVG up as a flat picture standing
on the ground, seen from both sides. See-through parts stay see-through, so
a cut-out PNG really is cut out, in its shadow too. Big pictures are scaled
down to 2048 pixels on their longer side.

Logos and pictures are copied into Saf3D's own folder, so a scene keeps
working if the original file moves. Files bigger than 32 MB aren't opened.

### Export

Export model… in the scene bead's pill writes the whole scene for other 3D
apps; Export… on an object's bead writes just that object. Pick glTF binary
(`.glb`, one file, the default) or OBJ (`.obj`, with its `.mtl` and any
picture PNGs beside it). The shapes, text, logos and pictures go out with
one flat colour, shine and see-through amount per material. Ground, water,
lights, hidden objects and patterns stay behind.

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

- Stage 1: first pictures. Shapes, materials, sky, camera, rendering, PNG
  saving, kept scenes.
- Stage 2 (this one): text, logos and picture objects, plus OBJ and glTF
  export.
- Stage 3: terrain.
- Stage 4: everything else.

MIT licensed.
