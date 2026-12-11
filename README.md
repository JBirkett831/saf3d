# Saf3D

Saf3D is Safyre's 3D designer. You build a scene from simple shapes, solid
3D text, logos, pictures, sculpted terrain, rocks, trees, blobs and imported
models, cut and join them, give them materials (chrome, glass, water, wood,
picture textures, layered patterns, smoke and more), light it, and render
it into a picture with a ray tracer: real mirror reflections, glass that
bends light, sharp or soft shadows, and 3D clouds. Models can be exported
for other 3D apps.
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

The Add pill has two columns: Sphere, Cube, Cylinder, Cone, Torus, Pyramid,
Disc, Square, Blob, Rock, Tree, Ground, Water, Slab, Clouds, Terrain, Light,
Spot light, Square light, Area light, Text, Logo…, Picture… and Model….
Right-click an object's bead for Duplicate,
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
  and Ungroup (Ctrl+Shift+G) takes a group apart. Dragging one object's
  bead onto another's groups those two, as Group would; let go anywhere
  else and nothing happens. Nothing moves in the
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

### Picture textures

The material pill's **Picture…** row opens the Picture pill. **Choose
picture…** opens a PNG, JPEG or SVG and wraps it around the object. Its
colors replace the material's color, and its see-through parts are ignored
(See-through still comes from the material). With a picture set, the pill
shows its name with **Remove**, then:

- **Mapping:** how the picture wraps the object.
  - **Flat:** projected straight on from the front, repeating across.
  - **Box:** each side gets the picture from its own direction. This is
    the default.
  - **Cylinder:** wrapped around once, like a label on a can.
  - **Sphere:** wrapped around once, like a map on a globe.
- **Picture scale:** how big the picture is on the object.

Choosing another picture keeps the mapping and scale. Terrain bands (Flats,
Cliffs and Peaks) can each have their own picture. The picture lands on the
material whose pill you chose it from, even if you've selected something
else by then. Pictures are kept in Saf3D's own folder like picture objects,
scaled down to 2048 pixels, and the preview shows them too.

### Layers

The material pill's **Layers…** button (with the count, such as
`Layers… (2)`) opens the Layers pill. A material can have up to 4 layers,
each a pattern laid over it. **Add layer** adds one, and each layer has:

- **Pattern:** Checker, Marble, Wood, Stone, Noise, Clouds, Rust, Stripes or
  Rings.
- **Changes:** what the pattern changes where it's strong.
  - **Color:** blends toward the layer's **Color**. A new layer starts at
    the material's second color.
  - **Gloss, Mirror or See-through:** raises that property toward full.
  - **Bump:** adds bumps in the pattern's shape.
- **Amount:** how strongly it shows (0 to 1).
- **Layer scale:** the pattern's size.

Each layer's **Remove** takes it away. Layers apply in order, over the
picture texture if there is one. For example, Marble with gold veins that
also raise Mirror makes gold-veined marble that shines along its veins. The
preview tints by Color layers' average color and doesn't show the others.

### Volumes and clouds

The material pill's **Volume…** button opens the Volume pill, on shapes
that can hold a volume: Sphere, Cube, Cylinder, Cone, Torus, Pyramid, Blob,
Rock, Tree (its Bark), Text, Logo, Terrain (its Flats band), Model, Slab and
Clouds. Turn **Volume** on
and the object has no surface any more; it's filled with smoke or fog that
light passes into. Its rows are:

- **Density:** how thick it is, 0.01 to 10 per unit.
- **Volume color:** the color it scatters. It starts as the material's
  color.
- **Patchiness:** 0 is even, and 1 is wispy and broken up.

The sun and the moon light a volume and cast its shadows. Draft, Good and
Best take more steps through it each. The preview draws a volume as a
see-through shape in its color.

**Clouds** in the Add pill puts an endless layer of cloud 20 units above
where you look. It's 4 units thick (its Size Y) and its material is a white
`Cloud` volume. Its Patchiness sets how much sky shows: 0 is overcast and
higher values break it into puffs. Cloud layers fade out with distance, so
they don't end in a hard line on the horizon.

The Sky pill's **3D clouds** switch draws the sky's own clouds as a real
layer of cloud instead of a flat picture. They have white tops and gray
bases, and they cast shadows on the ground. While it's on, the pill shows:

- **Cloud thickness:** 30 to start, from the cloud height upward.
- **Cloud density:** 0.15 to start. Higher gives darker bases and deeper
  shadows.

The **Clouds** (cover), **Cloud height** and **Cloud scale** rows work for
both kinds of sky cloud. 3D clouds make renders slower.

### Slabs

**Slab** in the Add pill is an endless flat layer, 2 units thick (its Size
Y), whose top is where you put it. It starts as Water, so it shows the
ground through its depth and bends light like a real body of water. With
Glass it's a sheet of glass, and with a volume it's a layer of fog. Like
Ground and Water, it can't be turned. The preview draws it as a big box.

### Booleans

Things in a group can cut and join each other. Select one thing inside a
group (Alt+click it in the view) and its pill has a **Combine** row:

- **Normal:** it's just itself. Everything starts Normal.
- **Joins:** it merges with the group's other joined things into one solid.
- **Keeps overlap:** the solid keeps only the part inside it. With nothing
  joined, the first Keeps overlap thing is where the solid starts, so two
  overlapping glass spheres both set to Keeps overlap make a lens.
- **Cuts:** it's carved out of the solid. A cube that Joins with three
  spheres that Cut has three round hollows. A group with only cutters shows
  nothing.

The renderer works the solid out exactly, so cut glass still bends light,
cut mirrors still reflect and a cut volume is still smoke. A cut face takes
the cutter's material. Shadows follow the cut shape too.

- Shapes, text, logos, models, rocks, trees, blobs, terrains (as closed
  slabs) and slabs can take part. Disc, Square, pictures, Ground, Water and
  Clouds can't: they have no Combine row and stay Normal.
- Groups nest: a group inside a group that has its own cuts or joins acts
  as one solid in the outer group's, with its own Combine row.
- Grouping things that all share one Combine value keeps the solid's
  shape: the new group takes that value. Ungrouping sets the freed things
  back to Normal.
- A click on the solid selects its group; Alt+click selects the part.
- The preview draws the parts whole: cutters see-through red, Keeps
  overlap parts see-through blue. Render to see the result.
- Export writes the parts whole and separately, not the cut solid.

### Blobs

**Blob** in the Add pill is a soft ball, a metaball. Blobs that touch melt
into one smooth surface, like drops of mercury. Blobs in the same group, or
blobs that are all outside groups, melt together, up to 64 at a time (more
than that melt in sets of 64).

- **Strength** (0.1 to 2, 1 to start): a stronger blob is bigger and pulls
  harder on its neighbors.
- Size and Turn stretch a blob into a squashed or stretched ball.
- A melted set uses its first blob's material all over, and it's a closed
  shape, so glass and volumes work. In booleans it's one part: setting
  Combine on any of its blobs sets it for all of them.
- The preview and Export use a mesh of the surface; the render uses the
  exact surface.

### Rocks and trees

**Rock** in the Add pill is a boulder in the Rock material. Its pill has:

- **Seed:** which rock. **New rock** picks a fresh one.
- **Roughness** (0 to 1, 0.6 to start): how lumpy it is.
- **Sharpness** (0 to 1, 0.4 to start): from rounded to cut into flat
  faces.

A rock is always a closed shape, so it can be glass or hold a volume.

**Tree** in the Add pill is a leafy tree 6 units tall, with Wood bark and
dark green leaves. Its pill has:

- **Kind:** Leafy (round clumps of leaves), Conifer (stacked cones) or Palm
  (a curved trunk with a crown of long fronds).
- **Seed:** which tree. **New tree** picks a fresh one.
- **Height**, **Trunk** (how thick it is) and **Branches** (1 to 4: how
  many times it branches; for a conifer, its tiers, and for a palm, its
  rings of fronds).
- **Leaf size** and **Leaf density**.
- **Bark** and **Leaves:** each opens the material pill for that part.
  Bark is the tree's own material. Leaves can't hold a volume.

Export writes a tree with two materials, its bark and its leaves.

### Lattices

The Terrain pill's **Symmetric lattice** switch (lit when on, after
Resolution) mirrors a terrain below its base into a closed, floating shape,
like a crystal: the same heights above and below, joined at the rim, with
no skirt and no bottom. The bands go by distance from the middle, so both
tips get snow. A new terrain sits on the ground, so move a lattice up by
its height to see all of it. The Islands style, whose edges are flat, makes
a single crystal; flat parts of a terrain stay a thin flat plate. Export
writes the closed shape.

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
out with one flat color, shine and see-through amount per material; a
terrain goes out as its mesh with its Flats material, rocks and melted
blobs as their meshes, and trees with their bark and leaves. Booleans go
out as their separate parts, uncut. Ground, water, slabs, clouds, lights,
hidden objects, patterns, picture textures, layers and volumes stay
behind. In a `.glb`, groups stay groups.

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

Save PNG… can also save a JPEG: pick the JPEG filter or end the name in
.jpg (quality 92).

## Stages

- Stage 1: first pictures. Shapes, materials, sky, camera, rendering, PNG
  saving, kept scenes.
- Stage 2: text, logos and picture objects, plus OBJ and glTF export.
- Stage 3: terrain, with brushes, styles, erosion, heightmaps and height
  and slope materials.
- Stage 4a: groups, multi-select, Replicate, Randomize and Align; spot,
  square and area lights with gels; render effects; time of day, moon,
  stars, rainbow and sun glow; OBJ and glTF model import.
- Stage 4b: picture textures, layered materials, volumes (smoke and fog),
  cloud layers, 3D sky clouds and slabs.
- Stage 4c (this one): booleans, blobs, rocks, trees and symmetric
  lattices.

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
- The preview shows no sky clouds, flat or 3D. Render to see them.
- A camera more than 1000 units above a cloud layer or the sky's 3D clouds
  doesn't see them.
- Volumes and clouds more than 1000 units from the camera aren't drawn.
- Where volumes overlap, each one's smoke is added on top of the other's
  in turn, rather than mixed into one.
- In a boolean, putting parts with different Combine values into a
  sub-group, or taking a boolean sub-group apart, can change the solid's
  shape.
- A boolean solid that is a volume (fog or smoke) takes its volume from its
  first part; the other parts' volumes are ignored.
- Patterns on a blob are laid out in its group's space (or the scene's),
  so they don't move or turn with that one blob.
- The preview shows cutters and Keeps overlap parts as tints, not as cut
  shapes. Render to see the cut.

## Scope

Stage 4c completes the goals list in Saf3D's design. These are out of
scope on purpose:

- animation of any kind;
- opening Bryce scene files or importing its materials;
- FBX import or export (OBJ and glTF cover the same uses);
- physically based path tracing as the main renderer (Saf3D keeps the
  classic ray-traced look);
- mesh sculpting, or other Blender-style modeling (polygon editing, UV
  unwrapping, rigging, physics). Terrains are the only sculpted surfaces.

MIT licensed.
