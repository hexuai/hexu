# Arena assets

## Artwork

Pictures of the **Agent arena**, generated for TPUI and reduced to one pixel grid. All sheets
are lossless WebP with one-bit transparency. An art pixel covers a whole number of screen
pixels, so do not resample them.

`fx.webp` holds slash, spark, lightning, fire and dust, 6 frames each. Each theme has a folder:

| File | Frames |
| --- | --- |
| `stage` | The scene, 640 × 224 |
| `fighter-a`, `fighter-b` | 20 poses in 5 columns, facing right, standing on one anchor |
| `beasts` | 12 poses in 4 columns, facing right. Beasts in liquid end with a splash |
| `judge`, `throne` | The judge close up and at the back of the stage: calm, thumb sideways, down, up |
| `busts`, `faces` | Portraits of both fighters |
| `letters` | Lettering in rows of 52 pixels |

`src/ui/arena/art.rs` holds the cell sizes, the anchors and the places on each stage. Change
both together. A new theme needs a folder, an entry in `art.rs` and one in `Theme::ALL`.

## Arena audio

Each `audio/*.pcm` file holds one headerless mono 24 kHz signed 16-bit little-endian PCM
clip. The `blue-` and `red-` prefixes identify fighters A and B.

Lobby clicks and animation events trigger cues in `src/arena/fight/antics.rs`. Clip selection,
volume, pitch, and battle timing live in `src/arena/fight/audio.rs`. Lobby cues with multiple
takes cycle independently. Each secret has its own sound regardless of discovery order.

New themes need fighter reactions and replies, jump, landing, dizziness, sky, and blackout
sounds, and cues for the pet, escaping beast, judge, and tokens.
