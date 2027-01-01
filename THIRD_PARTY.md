# Third-party work in Awesome Valorant

Every version is pinned by `Cargo.lock`. Made from `cargo tree`; refresh it when dependencies change.

## Bundled files

| What | From | Licence |
| --- | --- | --- |
| `assets/fonts/SV{Display,Title,Head,Num}` | Archivo (variable), cut to the widths and weights SexyVal uses, renamed | SIL OFL 1.1, `assets/fonts/OFL-Archivo.txt` |
| `assets/fonts/SVSans` | Geist (variable), same treatment | SIL OFL 1.1, `assets/fonts/OFL-Geist.txt` |
| `assets/icons` | Phosphor Icons | MIT, `assets/icons/LICENSE-phosphor.txt` |
| `assets/data/skin-prices.json` | SexyVal 3.0.1's price list, taken from the VALORANT Wiki | As SexyVal ships it. Check the wiki's text licence before a release. |

Skin pictures and clips are Riot's, loaded from valorant-api.com and Riot's own server while the app runs. None are bundled.

## Changed copies

| What | From | Licence | Changed |
| --- | --- | --- | --- |
| `vendor/gpui_renderer_d3d11` | GPUI 0.3.0 (Zed Industries), crates.io | Apache-2.0, `LICENSE-APACHE` in it | `trim_after_next_frame` and its call in `draw`; nothing else |

## Code taken over

| What | From | Licence | Changed |
| --- | --- | --- | --- |
| `crates/recorder/src/nvidia.rs`, and the way through Windows in `encoder.rs` | [Crust](https://github.com/kleo6647/Crust) 1.0.6 | MIT, `crates/recorder/LICENSE-crust.txt` | H.264 only, NVIDIA's interface 12.2 instead of 13.1 (older drivers), sizes and places checked against NVIDIA's header, this recorder's types |
| The rules for holes and early stamps in `mix.rs`, the capture loop's in `gpu.rs` and `recorder.rs`, and when its thread may go before other programs | the same | the same | written anew |

## Read, not copied

For clips (2027-01-01) the code of 33 open-source recorders was read, among them Segra (its use of the game's log gave the idea for the round borders), OBS, Rewarp, Clutch and Rewind (GPL: nothing taken), and Clipit, metal-tv and cliprs (MIT). That Valorant frames your own kills in yellow is known to all that look for kills. The detector here was written anew and tested on 157 real frames of another project, which aren't in this repository because they show other players' names.

`C:\vibecoded\rust-refs` holds projects read for ideas. **gravecord is GPL-3.0: nothing from it is copied or translated.** The two GPUI Kit skills in `.claude/skills` come from the GPUI Kit repository (Apache-2.0) and are not part of the app.

## Crates, by licence

**MIT OR Apache-2.0** (217): accesskit v0.24.1, accesskit_consumer v0.38.0, accesskit_windows v0.34.0, allocator-api2 v0.2.22, annotate-snippets v0.12.18, anstyle v1.0.15, anyhow v1.0.105, arc-swap v1.9.5, arraydeque v0.5.1, arrayvec v0.7.9, async-compression v0.4.56, backtrace v0.3.77, base64 v0.22.1, base64 v0.23.1, bit_field v0.10.4, bitflags v1.3.2, bitflags v2.13.3, block-buffer v0.10.4, block-buffer v0.12.3, bstr v1.14.0, cfg-if v1.0.5, compression-codecs v0.4.51, compression-core v0.4.34, cookie v0.18.4, core_detect v1.0.0, cpufeatures v0.2.17, cpufeatures v0.3.2, crc32fast v1.5.6, crossbeam-deque v0.8.8, crossbeam-epoch v0.9.21, crossbeam-utils v0.8.23, crypto-common v0.1.7, crypto-common v0.2.2, dary_heap v0.3.9, data-url v0.3.2, deranged v0.5.9, digest v0.10.7, digest v0.11.3, dirs v6.0.0, dirs-sys v0.5.0, displaydoc v0.2.7, document-features v0.2.12, dyn-clone v1.0.20, either v1.19.0, encoding_rs_io v0.1.8, enumn v0.1.14, errno v0.3.15, etagere v0.2.15, euclid v0.22.14, fast_image_resize v6.2.0, fdeflate v0.3.7, flate2 v1.2.0, font-types v0.12.7, form_urlencoded v1.2.3, futf v0.1.5, futures v0.3.34, futures-channel v0.3.34, futures-core v0.3.34, futures-executor v0.3.34, futures-io v0.3.34, futures-macro v0.3.34, futures-sink v0.3.34, futures-task v0.3.34, futures-util v0.3.34, getrandom v0.2.17, getrandom v0.3.4, getrandom v0.4.4, gif v0.14.2, glob v0.3.4, granit-parser v1.3.0, half v2.7.1, hash32 v0.3.1, hashbrown v0.16.1, hashbrown v0.17.2, heapless v0.9.4, heck v0.5.0, html5ever v0.27.0, http v1.6.0, httparse v1.10.1, hybrid-array v0.4.16, idna v1.1.0, image v0.25.10, image-webp v0.2.5, inventory v0.3.29, ipnet v2.12.3, itertools v0.11.0, itertools v0.14.0, itoa v1.0.19, libc v0.2.192, litrs v1.1.0, lock_api v0.4.14, log v0.4.35, lyon_geom v1.0.20, lyon_path v1.0.19, mac v0.1.1, markup5ever v0.12.1, markup5ever_rcdom v0.3.0, memmap2 v0.9.12, mime v0.3.18, multiversion v0.8.1, multiversion-macros v0.8.1, normpath v1.5.2, notify-types v2.3.1, num-conv v0.2.2, num-traits v0.2.19, num_cpus v1.17.0, once_cell v1.21.4, parking_lot v0.12.5, parking_lot_core v0.9.12, paste v1.0.15, percent-encoding v2.3.2, piper v0.2.5, png v0.18.1, polycool v0.4.0, powerfmt v0.2.1, ppv-lite86 v0.2.21, proc-macro-crate v3.5.0, proc-macro-error-attr3 v3.2.0, proc-macro-error3 v3.2.0, proc-macro2 v1.0.113, profiling v1.0.18, profiling-procmacros v1.0.18, qoi v0.4.1, quick-error v2.0.1, quote v1.0.47, rand v0.9.5, rand_chacha v0.9.0, rand_core v0.9.5, rayon v1.12.0, rayon-core v1.13.0, read-fonts v0.41.0, ref-cast v1.0.27, ref-cast-impl v1.0.27, regex v1.13.2, regex-automata v0.4.19, regex-syntax v0.8.12, reqwest v0.12.28, rle-decode-fast v1.0.3, ropey v2.0.0-beta.1, roxmltree v0.21.3, rustc-demangle v0.1.28, rustls-pki-types v1.16.0, rustversion v1.0.23, scopeguard v1.2.0, serde v1.0.230, serde-saphyr v1.3.0, serde_core v1.0.230, serde_derive v1.0.230, serde_derive_internals v0.30.0, serde_json v1.0.157, serde_repr v0.1.21, serde_spanned v0.6.9, serde_urlencoded v0.7.1, sha1 v0.10.7, sha2 v0.10.9, sha2 v0.11.3, shellexpand v3.1.2, simdutf8 v0.1.5, siphasher v1.0.6, skrifa v0.44.0, smallvec v1.16.7, smol_str v0.3.7, socket2 v0.6.7, stable_deref_trait v1.2.1, static_assertions v1.1.0, str_indices v0.4.4, string_cache v0.8.9, svg_fmt v0.4.5, syn v2.0.119, syn v3.0.12, sys-locale v0.3.2, target-features v0.1.6, tendril v0.4.3, thiserror v2.0.27, thiserror-impl v2.0.27, time v0.3.55, time-core v0.1.9, time-macros v0.2.32, tokio-rustls v0.26.6, toml v0.8.23, toml_datetime v0.6.11, toml_datetime v1.1.3+spec-1.1.0, toml_edit v0.22.27, toml_edit v0.25.22+spec-1.1.0, toml_parser v1.1.7+spec-1.1.0, toml_write v0.1.2, triomphe v0.1.17, ttf-parser v0.25.1, typenum v1.20.1, unicase v2.10.0, unicode-bidi v0.3.18, unicode-id v0.3.7, unicode-script v0.5.9, unicode-segmentation v1.14.0, unicode-vo v0.1.0, unicode-width v0.2.3, url v2.5.9, utf-8 v0.7.6, web-time v1.1.0, weezl v0.1.12, windows v0.62.2, windows-collections v0.3.2, windows-core v0.62.2, windows-future v0.3.2, windows-implement v0.60.2, windows-interface v0.59.3, windows-link v0.101.0, windows-link v0.2.1, windows-numerics v0.3.1, windows-registry v0.6.1, windows-result v0.4.1, windows-strings v0.5.1, windows-sys v0.101.0, windows-sys v0.61.2, windows-threading v0.2.1, windows-version v0.1.7, xml5ever v0.18.1

**MIT** (72): base62 v2.3.0, bytes v1.12.2, color_quant v1.1.0, convert_case v0.10.0, derive_more v2.1.1, derive_more-impl v2.1.1, fax v0.2.7, float-cmp v0.9.0, fluent-uri v0.1.4, fontdb v0.24.0, generic-array v0.14.7, globwalk v0.8.1, h2 v0.4.21, harfrust v0.12.0, http-body v1.1.0, http-body-util v0.1.5, hyper v1.13.1, hyper-util v0.1.22, imagesize v0.15.0, libflate v2.3.3, libflate_lz77 v2.3.0, libm v0.2.16, lsp-types v0.97.0, markdown v1.0.0, mime_guess v2.0.5, mio v1.2.6, new_debug_unreachable v1.0.6, phf v0.11.3, phf_shared v0.11.3, pico-args v0.5.0, precomputed-hash v0.1.1, rgb v0.8.53, rust-embed v8.14.0, rust-embed-impl v8.14.0, rust-embed-utils v8.14.0, rust-i18n v4.2.4, rust-i18n-macro v4.2.4, rust-i18n-support v4.2.4, schannel v0.1.31, schemars v1.2.3, schemars_derive v1.2.3, seahash v4.1.0, simd-adler32 v0.3.10, slab v0.4.12, spin v0.10.1, spin v0.9.9, strict-num v0.1.1, strum v0.28.0, strum_macros v0.28.0, synstructure v0.14.0, taffy v0.16.1, tiff v0.11.3, tokio v1.55.1, tokio-macros v2.7.2, tokio-util v0.7.20, tower v0.5.3, tower-http v0.6.11, tower-layer v0.3.3, tower-service v0.3.3, tracing v0.1.45, tracing-attributes v0.1.32, tracing-core v0.1.37, try-lock v0.2.5, want v0.3.2, webview2-com v0.39.1, webview2-com-macros v0.8.1, webview2-com-sys v0.39.1, which v8.0.7, winnow v0.7.15, winnow v1.0.5, xmlwriter v0.1.0, zmij v1.0.23

**Apache-2.0 OR MIT** (43): async-channel v2.5.0, async-executor v1.14.1, async-fs v2.3.0, async-io v2.7.0, async-lock v3.5.0, async-net v2.0.0, async-process v2.6.0, async-task v4.8.0, atomic-waker v1.1.2, blocking v1.7.0, concurrent-queue v2.5.0, const-oid v0.10.3, equivalent v1.0.3, event-listener v5.4.2, event-listener-strategy v0.5.4, fastrand v2.5.0, flume v0.12.0, fnv v1.0.7, futures-lite v2.7.0, idna_adapter v1.2.2, indexmap v2.15.0, kurbo v0.13.2, multiversion_no_op v1.0.0, no_std_io2 v0.9.4, nohash-hasher v0.2.0, parking v2.2.1, pin-project v1.2.0, pin-project-internal v1.2.0, pin-project-lite v0.2.19, polling v3.12.0, pollster v0.4.0, resvg v0.49.0, rustc-hash v2.1.5, simplecss v0.2.2, smol v2.0.2, svgtypes v0.16.2, usvg v0.49.0, utf8_iter v1.1.0, utf_types v1.0.0, uuid v1.30.0, waker-fn v1.2.0, wry v0.58.2, zeroize v1.9.2

**Apache-2.0** (24): gpui v0.3.0, gpui-base v1.2.0, gpui-component v1.2.0, gpui-component-macros v1.2.0, gpui-kit v1.2.0, gpui-kit-assets v1.2.0, gpui-macros v0.3.0, gpui-pre-macros v0.3.16, gpui_derive_refineable v0.3.0, gpui_http_client v0.3.0, gpui_platform v0.3.0, gpui_platform_windows v0.3.0, gpui_refineable v0.3.0, gpui_renderer_d3d11 v0.3.0, gpui_scheduler v0.3.0, gpui_shared_string v0.3.0, gpui_sum_tree v0.3.0, gpui_util v0.3.0, include-flate v0.3.5, include-flate-codegen v0.3.5, include-flate-compress v0.3.5, similar v2.7.0, sync_wrapper v1.0.3, unicode-linebreak v0.1.5

**Unicode-3.0** (22): icu_collections v2.4.0, icu_locale_core v2.4.0, icu_locale_fallback v2.4.0, icu_locale_fallback_data v2.4.0, icu_normalizer v2.4.0, icu_normalizer_data v2.4.0, icu_properties v2.4.0, icu_properties_data v2.4.0, icu_provider v2.4.0, icu_segmenter v2.4.0, icu_segmenter_data v2.4.0, litemap v0.8.3, potential_utf v0.1.6, tinystr v0.8.5, writeable v0.6.4, yoke v0.8.4, yoke-derive v0.8.4, zerofrom v0.1.8, zerofrom-derive v0.1.8, zerotrie v0.2.5, zerovec v0.11.9, zerovec-derive v0.11.7

**Unlicense OR MIT** (17): aho-corasick v1.1.5, byteorder v1.5.1, byteorder-lite v0.1.0, globset v0.4.22, ignore v0.4.35, jiff v0.2.46, jiff v1.1.1, jiff-core v0.1.8, jiff-core v1.1.1, jiff-tzdb v0.1.10, jiff-tzdb v1.0.0, jiff-tzdb-platform v0.1.3, jiff-tzdb-platform v1.0.0, memchr v2.8.4, same-file v1.0.6, walkdir v2.5.1, winapi-util v0.1.11

**BSD-3-Clause** (10): alloc-no-stdlib v3.0.0, alloc-stdlib v0.3.0, exr v1.74.3, lebe v0.5.3, sha1_smol v1.0.1, subtle v2.6.1, tiny-skia v0.12.0, tiny-skia-path v0.12.0, zstd v0.14.6, zstd-safe v8.5.0

**MIT OR Apache-2.0 OR Zlib** (4): raw-window-handle v0.6.2, zune-core v0.5.6, zune-inflate v0.2.56, zune-jpeg v0.5.19

**Zlib** (3): adler32 v1.2.0, foldhash v0.2.0, slotmap v1.1.1

**Zlib OR Apache-2.0 OR MIT** (3): bytemuck v1.25.2, bytemuck_derive v1.12.1, tinyvec v1.13.3

**Apache-2.0 OR ISC OR MIT** (3): hyper-rustls v0.27.11, rustls v0.23.49, rustls-native-certs v0.8.5

**0BSD** (2): enum-iterator v2.3.0, enum-iterator-derive v1.5.0

**MIT OR Zlib OR Apache-2.0** (2): miniz_oxide v0.8.9, miniz_oxide v0.9.1

**BSD-3-Clause OR Apache-2.0** (2): moxcms v0.8.2, pxfm v0.2.5

**ISC** (2): rustls-webpki v0.103.17, untrusted v0.9.0

**(MIT OR Apache-2.0) AND Unicode-3.0** (2): unicode-ident v1.0.27, unicode-normalization v0.1.26

**BSD-2-Clause OR Apache-2.0 OR MIT** (2): zerocopy v0.8.66, zerocopy-derive v0.8.66

**0BSD OR MIT OR Apache-2.0** (1): adler2 v2.0.1

**BSD-2-Clause** (1): arrayref v0.3.9

**BSD-3-Clause AND MIT** (1): brotli v9.1.6

**BSD-3-Clause OR MIT** (1): brotli-decompressor v6.4.2

**Apache-2.0 AND MIT** (1): dpi v0.1.2

**CC0-1.0 OR MIT-0 OR Apache-2.0** (1): dunce v1.0.5

**(Apache-2.0 OR MIT) AND BSD-3-Clause** (1): encoding_rs v0.8.44

**CC0-1.0** (1): notify v9.0.1

**MPL-2.0** (1): option-ext v0.2.0

**Apache-2.0 AND ISC** (1): ring v0.17.14

**Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT** (1): rustix v1.1.7

**Apache-2.0 OR BSL-1.0** (1): ryu v1.0.23

**BSL-1.0** (1): xxhash-rust v0.8.21

**BSD-3-Clause AND BSD-2-Clause** (1): zstd-sys v2.2.1+zstd.1.6.0
