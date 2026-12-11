# Saf3D

Saf3D is Safyre's 3D designer. You build a scene from simple shapes, solid
3D text, logos, pictures, sculpted terrain and imported models, give them
materials (chrome, glass, water, wood and more), light it, and render it
into a picture with a ray tracer: real mirror reflections, glass that bends
light, and sharp or soft shadows. Models can be exported for other 3D apps.
It follows Safyre's drop look: black and white, with glass beads and pills.
It never uses the network.

    cargo run
    saf3d --version

## Using it

Tools are beads down the edge. Hover one to see its name and key:

| Tool    | Key |
|---------|-----|
| Select  | V   |
| Turn    | R   |
| Size    | S   |
| Add     | A   |
| Terrain | T   |
| Camera  | C   |
| Sky     | K   |

The Add pill has Sphere, Cube, Cylinder, Cone, Torus, Pyramid, Disc, Square,
Ground, Water, Terrain, Light, Spot light, Square light, Area light, Text,
Logo…, Picture… and Model…. Right-click an object's bead for Duplicate,
Group (with two or more selected), Ungroup (on a group), Replicate… and
Randomize… (all but lights), Rename, Hide/Show, Edit material (not on
groups), Export… and Delete. The scene bead's pill has Back to gallery, New, Rename,
Render, Render size…, Effects…, Save PNG…, Export model…, Undo and Redo.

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

### Terrain

Add, then Terrain, puts a 10 x 2.5 x 10 Mountains landscape on the ground,
starting where you look and stretching away from you: grass on the flats,
rock on the steep slopes and snow on the peaks. Select it and choose the
Terrain tool (T) to sculpt it; with no terrain selected, the tool asks you
to pick one. Its pill has:

- **Brush:** Raise, Lower, Smooth, Flatten or Roughen, with **Brush size**
  (a share of the terrain's width) and **Strength**. Drag on the terrain to
  paint; the circle shows where. Each stroke is one undo step, and you see
  it change as you drag. Esc mid-stroke drops it.
- **Style:** Hills, Mountains, Ridges, Dunes, Islands or Terraces, with
  **Roughness** and **Seed**. **Make new** makes fresh heights from them
  (it replaces your sculpting, and can be undone).
- **Water erosion** carves channels and **Thermal erosion** slumps steep
  slopes, by **Erosion amount**. They work in the background ("Eroding…")
  and land as one undo step; once it's done, press again for more.
- **Resolution:** 128, 256, 512 or 1024 points a side.
- **Import heightmap…:** a PNG or JPEG becomes the heights (light is high),
  at the terrain's resolution. Only the middle square of a non-square image
  is used. Files bigger than 32 MB aren't opened.
- **Look:** the Flats, Cliffs and Peaks rows each open the material pill
  for that band, with the band's name at the top. **Cliff slope** is the
  steepness (in degrees) where flats turn to cliffs, and **Snow line** the
  height (0 to 1) where peaks begin.

Heights are kept in Saf3D's own folder like pictures. A terrain renders as
a closed slab, so it casts and takes shadows and sits in water like any
solid.

### Groups and arranging

- **Selecting more than one:** Shift+click an object (in the view or its
  bead) to add it to the selection, or Shift+click it again to take it
  out. A plain click selects one thing alone. The first one you selected
  leads: its pill shows, and Align lines the rest up with it.
- **Acting on the selection:** Delete, Duplicate, Hide, Group, Replicate
  and Randomize take everything selected. Dragging a selected object (or
  its move arrows) moves them all together; the turn and size handles act
  on the leading one only.
- **Group and Ungroup:** Group (Ctrl+G) puts the selection in a new group,
  and Ungroup (Ctrl+Shift+G) takes a group apart. Nothing moves in the
  world either way. A group shows as one bead with a group icon. Moving,
  turning or sizing it moves its things with it. Groups can hold groups:
  grouping things that are all in one group (two parts of a model, say)
  makes the new group inside it. A group left with nothing in it, by
  grouping, ungrouping or deleting its last thing, goes too.
- **Picking inside a group:** clicking any of a group's things in the view
  selects the whole group. Alt+click selects just that thing, to change it
  on its own.
- **Duplicate and Delete on a group** take everything in it. Ungrouping a
  hidden group hides the things it freed.
- **Replicate…** makes copies, each one step further on than the last.
  Its pill has **Copies** (1 to 100), **Move** (x, y, z), **Turn** (x, y,
  z, in degrees) and **Size** (x, y, z, a multiplier for each copy), then
  **Make copies**. It starts at 3 copies, each 2.5 units along X from the
  last.
- **Randomize…** scatters the selection. Its pill has **Move amount** (how
  far along each axis, at most, in world units), **Turn amount** (1 is up
  to half a turn, on every axis), **Size amount** (1 is up to 50% bigger
  or smaller, the same on every side) and **Seed**, then **Scatter**. The
  same seed always gives the same scatter. Lights only move and turn, in
  both: they have no size.
- **Align:** with two or more selected, the object pill gains an Align row:
  Left, Center X, Right, Bottom, Center Y, Top, Back, Center Z and Front.
  Each lines the others up with the leading object's edge or middle on that
  axis.

### Lights

Light is a point that shines every way. These shine one way, down from the
light until you turn it (each has a Turn row and handle):

- **Spot light:** a round cone of light.
- **Square light:** a square cone of light.
- **Area light:** a glowing rectangle. Its shadows are always soft.

Every light has **Strength**, **Range** and **Color**. Spot and square
lights add **Cone** (the full angle, 5° to 170°, 45° to start) and
**Softness** (how much of the edge fades). Area lights add **Width** and
**Height**. Point, spot and square lights have **Shadow softness**, which
makes their shadows soft when the Soft shadows effect is on.

Spot, square and area lights can also have a **Gel**: None, or a pattern
(Checker, Marble, Wood and the rest) cast as light and shadow in the
light's own color. **Gel scale** sizes the pattern.

### Effects

Effects… in the scene bead's pill turns on render effects. They are all off
to start, and each one makes renders slower.

- **Soft shadows**, with **Sun size** (in degrees): the sun's shadows get
  soft edges, and so do lights with Shadow softness.
- **Blurred reflections:** mirrors blur by each material's **Reflection
  blur** (a row in the material pill, after Mirror). Materials with
  Reflection blur 0 stay sharp.
- **Depth blur**, with **Blur** and **Focus distance**: things nearer or
  farther than the focus distance (in world units from the camera) go out
  of focus.
- **Sky light**, with **Sky light amount**: light from the whole sky, so
  shaded sides take the sky's color and corners darken.

The same scene still gives the same picture every time.

### Sky

The Sky pill gains these rows:

- **Time of day** (0 to 24 hours) moves the sun: it rises in the east at
  6, is highest at 12 and sets in the west at 18. At night the sun gives
  no light and the sky darkens to night blue.
- **Sun glow** puts a halo around the sun.
- **Moon**, with **Moon phase** (0 new, 1 full). It gives a faint cool
  light when it's up.
- **Stars**, with **Star density**. They show only where the sky is dark.
- **Rainbow**, with **Rainbow strength**. It shows opposite the sun while
  the sun is between 0° and 42° up, and is stronger in haze or fog.

### Models

Add, then Model…, opens a 3D model:

- **OBJ** (`.obj`), with the colors from its `.mtl` file if that sits
  beside it.
- **glTF** (`.glb`, or `.gltf` with its data inside the file), with each
  material's base color, metal and roughness.

It arrives as a group named after the file, with a part for each material
in an OBJ, or each mesh piece in a glTF. It's centered, sized so its
longest side is 2 units, and stands on the ground in front of you. Saf3D
says how many parts came in. Textures aren't read, only colors. Like
pictures, the model is copied into Saf3D's own folder. Files bigger than
64 MB, or with more than 2 million triangles, aren't opened.

### Export

Export model… in the scene bead's pill writes the whole scene for other 3D
apps; Export… on an object's bead writes just that object (or a group,
with what shows in it, such as one imported model). Pick glTF binary
(`.glb`, one file, the default) or OBJ (`.obj`, with its `.mtl` and any
picture PNGs beside it). The shapes, text, logos, pictures and models go
out with one flat colour, shine and see-through amount per material; a
terrain goes out as its mesh with its Flats material. Ground, water,
lights, hidden objects and patterns stay behind. In a `.glb`, groups stay
groups.

### Shortcuts

- Delete or Backspace: delete the selection (nothing happens if nothing is
  selected)
- Ctrl+D: duplicate the selection
- Ctrl+G: group the selection; Ctrl+Shift+G: ungroup
- Shift+click: add to or take from the selection; Alt+click: a thing
  inside a group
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
- Stage 2: text, logos and picture objects, plus OBJ and glTF export.
- Stage 3: terrain, with brushes, styles, erosion, heightmaps and height
  and slope materials.
- Stage 4a (this one): groups, multi-select, Replicate, Randomize and
  Align; spot, square and area lights with gels; render effects; time of
  day, moon, stars, rainbow and sun glow; OBJ and glTF model import.
- Stages 4b and 4c: the rest.

## Known limits

- Imported models are capped at 2,000 parts. Parts with the same material
  are merged first. A model that still has more parts than that isn't
  opened.
- glTF sparse, quantized and Draco-compressed data isn't read, and neither
  are `.gltf` files whose data is in a separate file.
- Saf3D keeps imported models in memory once read, up to 8 million
  triangles in all. A big scene with many models can use over 1 GB; past
  the limit, a model is read from its file again when it's needed.
- Groups can't be made or taken apart when that would change a part's
  shape (a skew, such as a turned thing inside a group sized unevenly).
  Saf3D says so and changes nothing.
- The moon always sits opposite the sun, so a moon and a rainbow never
  show at the same time.

MIT licensed.
