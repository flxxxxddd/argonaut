# Third-party notices

The sources of Argonaut are under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.
What was not written for Argonaut keeps its own license.

## In this repository

| What | Where | License |
|:--|:--|:--|
| [Tabler Icons](https://tabler.io/icons), copyright (c) 2020-2026 Paweł Kuna | `crates/ui/icons`, except `model-*.svg` | [MIT](crates/ui/icons/LICENSE) |
| [models.dev](https://models.dev), copyright (c) 2025 models.dev | `crates/engine/src/known.json`, made from it by `scripts/known.py` | [MIT](crates/engine/src/known.LICENSE) |
| [Vela Sans](https://github.com/sharanda/manrope), copyright 2019 The Manrope Project Authors, 2021 The Vela Sans Project | `crates/ui/fonts` | [OFL-1.1](crates/ui/fonts/OFL.txt) |

The signs of the makers of models, `model-*.svg`, are trademarks of their owners. They only say whose model it is.

Formulas are drawn with the [KaTeX fonts](https://github.com/KaTeX/katex-fonts), copyright (c) 2009-2010 Design Science, Inc.,
2014-2018 Khan Academy, under [OFL-1.1](https://openfontlicense.org). They come unchanged with the crate `ratex-katex-fonts`.

Icons and fonts are built into the program, so this file goes along with the binaries.

## Beside the program

A release brings `argonaut-whisper`: that is `whisper-cli` of [whisper.cpp](https://github.com/ggml-org/whisper.cpp),
copyright (c) 2023-2026 The ggml authors, under MIT, built unchanged by `scripts/build-whisper.sh`. The model of speech is
loaded only when you ask for it: Whisper large-v3-turbo by OpenAI, under MIT, in the form of ggml.

The voice that reads aloud is [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) by Supertone Inc. It is not a part
of a release: its files are loaded from there, unchanged, only when you ask for them. They are under the
[OpenRAIL-M license](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE), which also says what the voice may not
be used for.

## Rust crates

All of them come from crates.io and are listed in `Cargo.lock`. Nearly all are under MIT, Apache-2.0, BSD, ISC, Zlib or
Unicode-3.0. GPUI, which draws the window, is under Apache-2.0.

These are not in that group, and are used unchanged:

- `cssparser`, `cssparser-macros`, `dtoa-short`, `selectors` and `option-ext` are under MPL-2.0. Their sources are on
  [crates.io](https://crates.io). `cbindgen` is a tool of the build, `dwrote` belongs to Windows.
- `webpki-roots` is under CDLA-Permissive-2.0, `tiny-keccak` under CC0-1.0.

Whoever hands out binaries has to pass the notices of the crates along.
[cargo-about](https://github.com/EmbarkStudios/cargo-about) can collect them.

## Programs that are started

bubblewrap, git, ImageMagick, poppler, notify-send and others are run as separate programs when they are installed. They
are not a part of Argonaut. The list is in [docs/install.md](docs/install.md#what-it-uses).

Three of them can be loaded with a button in the settings, from the pages of their makers and unchanged. None is a part of a
release:

- [Obscura](https://github.com/h4ckf0r0day/obscura), a browser without a window, under Apache-2.0.
- [AXe](https://github.com/cameroncooke/AXe), hands for the simulator of Xcode, under GPL-3.0.
- [x86sim](https://github.com/x86sim/x86sim), the simulator of Apple on Linux, under GPL-3.0. It loads files of Apple from
  Apple, under the terms of Apple, see [docs/install.md](docs/install.md#iphones-on-a-computer-that-is-not-a-mac).
