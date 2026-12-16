<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->


# Vitruvian Desktop Relay: marketing images

Product images for the website, blog posts, store listings and social posts.
They follow the house style of the site's other hero images: dark navy
blueprint, thin steel-blue line art, one orange accent. None of them contains
text, so headlines and captions go on top in whatever layout uses them.

| Image | Shows | Use it for |
|---|---|---|
| [hero.jpg](./hero.jpg) (16:9) | A phone and a browser reach a laptop through a shield | Page headers, social cards, the README |
| [approval.jpg](./approval.jpg) (4:3) | A request from a chat lands as an Allow/Deny dialog on the Mac | "You approve every action" |
| [rules-locked.jpg](./rules-locked.jpg) (4:3) | A robot hand stopped short of a locked rules panel (your `rules.toml`, which only you edit) | "Your rules live on your Mac, not in the cloud" |
| [pause.jpg](./pause.jpg) (4:3) | A switch turned off and the link broken | "Pause everything with one switch" |
| [mark.jpg](./mark.jpg) (1:1) | A shield medallion in a tile | Avatars and listing tiles. Not a finished app icon: it has a background, not transparency |

## How they were made

Generated on 2026-12-03 with Gemini's Nano Banana image model, through the
Antigravity CLI (`agy`). To make a new one, run from an empty folder:

```sh
agy --mode accept-edits -p "Use your image generation tool (Nano Banana) to create ONE image named <name>. Run no shell commands. Reply with only the saved file path. Image spec: <scene> <style>"
```

The style sentence, the same for every image:

> No text, no letters, no logos, no words anywhere. Style: dark navy background
> (#0b1117) with a faint blueprint grid and thin sacred-geometry circles, all
> objects drawn as thin steel-blue (#8fb0cc) technical line art, with exactly
> one glowing orange (#e8673a) accent. Calm, precise, premium, lots of negative
> space.

The scenes:

- **hero**: wide 16:9. On the left a smartphone and a web browser window with a
  small chat bubble; on the right an unbranded laptop whose screen shows a
  small dialog with two buttons; between them a glowing orange arc passes
  through a circular medallion holding a shield with a check mark.
- **approval**: 4:3. Close-up of a laptop screen showing a permission dialog
  with placeholder lines and two buttons; the right-hand button glows orange
  under a cursor; a chat bubble at the upper left links to the dialog by a
  dotted path.
- **rules-locked**: 4:3. A settings panel of sliders and toggles sealed by one
  orange padlock; a robotic hand reaches in from the left and stops at a
  transparent barrier.
- **pause**: 4:3. A large toggle switch, off, its knob glowing orange; behind
  it the arc between a phone and a laptop is broken in the middle.
- **mark**: 1:1. A rounded tile holding a medallion of concentric rings with an
  orange shield and check mark, an orange arc passing behind it.

The model writes a JPEG; each was re-saved at quality 72 with `sips` to keep it
near 100 KB.
