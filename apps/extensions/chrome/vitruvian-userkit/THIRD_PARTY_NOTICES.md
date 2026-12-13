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

# Third-party notices

Vitruvian Userkit is built from the unmodified source of two projects. Each keeps its own
licence; the combined extension is distributed under the GNU GPL, version 3 ([LICENSE](LICENSE)).

| Project | Copyright | Licence | Licence text |
|---|---|---|---|
| [Stylus](https://github.com/openstyles/stylus) | Stylus Team; portions © 2005–2014 Jason Barnabe (Stylish) | GPL-3.0-only | [upstream-stylus/LICENSE](upstream-stylus/LICENSE) |
| [Violentmonkey](https://github.com/violentmonkey/violentmonkey) | © 2017 Gerald and contributors | MIT | [upstream-violentmonkey/LICENSE](upstream-violentmonkey/LICENSE) |

Userkit's own pages also ship two typefaces from the Vitruvian design system, in
`userkit/design-system/fonts/` with their licence:

| Font | Copyright | Licence |
|---|---|---|
| [IBM Plex Sans](https://github.com/IBM/plex) | © 2017 IBM Corp., Reserved Font Name "Plex" | SIL Open Font License 1.1 (`fonts/OFL.txt`) |
| [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) | © 2020 The JetBrains Mono Project Authors | SIL Open Font License 1.1 (`fonts/OFL.txt`) |

Each project bundles third-party packages into its build. `tools/notices.mjs` lists every one,
with its licence text, in `THIRD_PARTY_NOTICES.txt` inside each release zip, from the upstream's
own lockfile at the pinned commit.

Userkit is not affiliated with or endorsed by the Stylus or Violentmonkey projects. "Stylus"
and "Violentmonkey" are used only to credit them.
