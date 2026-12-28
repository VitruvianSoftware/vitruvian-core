# Changelog

## [0.1.96](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.95...vitruvian-remote-v0.1.96) (2026-12-28)


### Bug Fixes

* **vitruvian-remote:** eliminate TCPMetadata retain cycle, agent spawn-loop leak, and idle polling churn ([#7216](https://github.com/VitruvianSoftware/vitruvian-core/issues/7216)) ([bc6e4b4](https://github.com/VitruvianSoftware/vitruvian-core/commit/bc6e4b4830f65368a8cd996e58f28050e3cb4e7a))

## [0.1.95](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.94...vitruvian-remote-v0.1.95) (2026-12-21)


### Bug Fixes

* **vitruvian-remote:** find the phone to mirror when adb's discovery sees nothing ([#7129](https://github.com/VitruvianSoftware/vitruvian-core/issues/7129)) ([73c7a5e](https://github.com/VitruvianSoftware/vitruvian-core/commit/73c7a5eba025ea86fad0e67fa19b55c58d04cfb0))

## [0.1.94](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.93...vitruvian-remote-v0.1.94) (2026-12-18)


### Bug Fixes

* **vitruvian-remote:** show the Mac's real memory pressure, load, battery and throttling ([#6970](https://github.com/VitruvianSoftware/vitruvian-core/issues/6970)) ([f882bb9](https://github.com/VitruvianSoftware/vitruvian-core/commit/f882bb92d04130535452c1cbfe955a36453ab731))

## [0.1.93](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.92...vitruvian-remote-v0.1.93) (2026-12-18)


### Features

* **vitruvian-remote:** default phone mirror to live screen and add pin-on-top toggle ([#6952](https://github.com/VitruvianSoftware/vitruvian-core/issues/6952)) ([d5343ea](https://github.com/VitruvianSoftware/vitruvian-core/commit/d5343ea6ae8e8f9a6276f1b449f6d0881740a05f))


### Bug Fixes

* **vitruvian-remote:** keep the pairing when Connect is tapped on the same Mac ([#6954](https://github.com/VitruvianSoftware/vitruvian-core/issues/6954)) ([b08e6b5](https://github.com/VitruvianSoftware/vitruvian-core/commit/b08e6b5f87ce3120e48aafe17b15bd9b87e37e25))

## [0.1.92](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.91...vitruvian-remote-v0.1.92) (2026-12-18)


### Features

* **vitruvian-remote:** add phone pointer/navigation, vCard contacts export, and text sharing UI ([#6895](https://github.com/VitruvianSoftware/vitruvian-core/issues/6895)) ([a08b65f](https://github.com/VitruvianSoftware/vitruvian-core/commit/a08b65f43474f4e52113c4843db3c5f9626f3994))

## [0.1.91](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.90...vitruvian-remote-v0.1.91) (2026-12-18)


### Features

* **vitruvian-remote:** native phone mirror window, with dragging files both ways ([#6736](https://github.com/VitruvianSoftware/vitruvian-core/issues/6736)) ([4a1ef80](https://github.com/VitruvianSoftware/vitruvian-core/commit/4a1ef80f420e9052f8ea5bca4c3cda2b4a64611e))


### Performance Improvements

* **extensions:** eliminate idle CPU wakeups in code, remote-agent, and scribe ([#6838](https://github.com/VitruvianSoftware/vitruvian-core/issues/6838)) ([93a97e6](https://github.com/VitruvianSoftware/vitruvian-core/commit/93a97e612cebf345f1cd6e24f47ad342efe064c5))

## [0.1.90](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.89...vitruvian-remote-v0.1.90) (2026-12-17)


### Features

* **vitruvian-remote:** name the app that asks on its Allow card ([#6810](https://github.com/VitruvianSoftware/vitruvian-core/issues/6810)) ([2709f5a](https://github.com/VitruvianSoftware/vitruvian-core/commit/2709f5a4576a8cffd73c0556bd33a9fc1c7d107b))


### Bug Fixes

* **vitruvian-remote:** use mock host ops in kdeconnect_lan tests ([#6811](https://github.com/VitruvianSoftware/vitruvian-core/issues/6811)) ([3970a15](https://github.com/VitruvianSoftware/vitruvian-core/commit/3970a15d70f4ef857941abe3bfdf3b4bd1e30a64))

## [0.1.89](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.88...vitruvian-remote-v0.1.89) (2026-12-17)


### Features

* **vitruvian-remote,vitruvian-atrium,vitruvian-sdk:** clickable phone notifications open in the mirror ([#6721](https://github.com/VitruvianSoftware/vitruvian-core/issues/6721)) ([81be3ce](https://github.com/VitruvianSoftware/vitruvian-core/commit/81be3ceaeb268cc5e20495941fa680fa42aa2ad8))
* **vitruvian-remote:** add Mac remote keyboard UI, URL sharing UI, and multi-phone switcher ([#6755](https://github.com/VitruvianSoftware/vitruvian-core/issues/6755)) ([c89a429](https://github.com/VitruvianSoftware/vitruvian-core/commit/c89a429a851b2cbd76fef647fd225ff35b3e34ee))

## [0.1.88](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.87...vitruvian-remote-v0.1.88) (2026-12-16)


### Features

* **vitruvian-remote:** mirror the phone on the Mac while it stays locked ([#6708](https://github.com/VitruvianSoftware/vitruvian-core/issues/6708)) ([763cd2e](https://github.com/VitruvianSoftware/vitruvian-core/commit/763cd2e0ccc57f4b4c4fe5b9107d6ec12061602a))

## [0.1.87](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.86...vitruvian-remote-v0.1.87) (2026-12-16)


### Features

* **vitruvian-remote:** add oMLX server monitoring to macagent and Android app ([#6674](https://github.com/VitruvianSoftware/vitruvian-core/issues/6674)) ([eb63806](https://github.com/VitruvianSoftware/vitruvian-core/commit/eb63806a463a92e2cf90d5dd4cb7c76bea468a4c))

## [0.1.86](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.85...vitruvian-remote-v0.1.86) (2026-12-15)


### Features

* **vitruvian-remote:** pair by scanning one QR code, then a setup checklist ([#6594](https://github.com/VitruvianSoftware/vitruvian-core/issues/6594)) ([a40793f](https://github.com/VitruvianSoftware/vitruvian-core/commit/a40793f8859199b792f70e8d4043a9fb78d9bbb0))

## [0.1.85](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.84...vitruvian-remote-v0.1.85) (2026-12-15)


### Features

* **vitruvian-remote:** verify-release --save keeps the checked APK ([#6586](https://github.com/VitruvianSoftware/vitruvian-core/issues/6586)) ([9430206](https://github.com/VitruvianSoftware/vitruvian-core/commit/9430206a79216899d87e0afc2c7258a4d760fba6))

## [0.1.84](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.83...vitruvian-remote-v0.1.84) (2026-12-15)


### Features

* **vitruvian-remote:** verify-release checks the release phones are offered ([#6584](https://github.com/VitruvianSoftware/vitruvian-core/issues/6584)) ([73c9ef4](https://github.com/VitruvianSoftware/vitruvian-core/commit/73c9ef446b35658a321fab0d194123ba053fc644))

## [0.1.83](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.82...vitruvian-remote-v0.1.83) (2026-12-15)


### Features

* **vitruvian-remote:** sign releases with Vitruvian's own release key ([#6567](https://github.com/VitruvianSoftware/vitruvian-core/issues/6567)) ([d15cb4d](https://github.com/VitruvianSoftware/vitruvian-core/commit/d15cb4d773e548b442b756822ecb5982d575f968))

## [0.1.82](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.81...vitruvian-remote-v0.1.82) (2026-12-14)


### Bug Fixes

* **vitruvian-remote:** tell people a new signing key needs a one-time reinstall ([#6558](https://github.com/VitruvianSoftware/vitruvian-core/issues/6558)) ([c28f1f4](https://github.com/VitruvianSoftware/vitruvian-core/commit/c28f1f45d5929747725486162b20dab5b3955c2d))

## [0.1.81](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.80...vitruvian-remote-v0.1.81) (2026-12-12)


### Features

* **remote:** the Mac agent becomes an app and shows its permissions up front ([#6398](https://github.com/VitruvianSoftware/vitruvian-core/issues/6398)) ([f813225](https://github.com/VitruvianSoftware/vitruvian-core/commit/f813225de60869cf546fcd0ebdd3d55bbdf86e6f))

## [0.1.80](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.79...vitruvian-remote-v0.1.80) (2026-12-09)


### Bug Fixes

* **vitruvian-remote:** read macOS volume via CoreAudio and watch WindowServer Mach ports ([#6257](https://github.com/VitruvianSoftware/vitruvian-core/issues/6257)) ([6af4b31](https://github.com/VitruvianSoftware/vitruvian-core/commit/6af4b311c91538e97f2a93ec765beff5b1eb9f2f))

## [0.1.79](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.78...vitruvian-remote-v0.1.79) (2026-12-09)


### Bug Fixes

* **vitruvian-remote:** register Finder workflow as a macOS Service instead of a Quick Action ([#6201](https://github.com/VitruvianSoftware/vitruvian-core/issues/6201)) ([a8ffa7f](https://github.com/VitruvianSoftware/vitruvian-core/commit/a8ffa7fa018479cc455cc5ead548c1de2f15bf12))

## [0.1.78](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.77...vitruvian-remote-v0.1.78) (2026-12-09)


### Bug Fixes

* **vitruvian-remote:** sign the Hub screen in again when its session expires ([#6186](https://github.com/VitruvianSoftware/vitruvian-core/issues/6186)) ([2d92f80](https://github.com/VitruvianSoftware/vitruvian-core/commit/2d92f80bcde9ef2959e470fb3243aaa3f12277b8))

## [0.1.77](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.76...vitruvian-remote-v0.1.77) (2026-12-09)


### Features

* **vitruvian-remote:** outbound KDE Connect LAN bridging, extended LAN packets, and opt-in Remote Keyboard IME ([#6161](https://github.com/VitruvianSoftware/vitruvian-core/issues/6161)) ([dd4a412](https://github.com/VitruvianSoftware/vitruvian-core/commit/dd4a4124e5ab43e5a592ec30d0bc205e53385c6b))

## [0.1.76](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.75...vitruvian-remote-v0.1.76) (2026-12-09)


### Features

* **vitruvian-remote:** add macOS Finder Send File context menu service ([#6153](https://github.com/VitruvianSoftware/vitruvian-core/issues/6153)) ([398a292](https://github.com/VitruvianSoftware/vitruvian-core/commit/398a292569e3038b140c8117f19bce7e0bc2d252))
* **vitruvian-remote:** image clipboard sync, Finder/clipboard share, and MMS photo/group support ([#6147](https://github.com/VitruvianSoftware/vitruvian-core/issues/6147)) ([87c1b1a](https://github.com/VitruvianSoftware/vitruvian-core/commit/87c1b1a7cb4ad75fe458f58024f7bb9adb2181e8))
* **vitruvian-remote:** native macOS media, artwork, battery alerts, and per-app rules ([#6131](https://github.com/VitruvianSoftware/vitruvian-core/issues/6131)) ([f5e27fe](https://github.com/VitruvianSoftware/vitruvian-core/commit/f5e27fed926d18cbe8d08faa52c595ed5457974f))

## [0.1.75](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.74...vitruvian-remote-v0.1.75) (2026-12-08)


### Features

* **vitruvian-remote:** a switch for each kind of push, only questions on by default ([#6115](https://github.com/VitruvianSoftware/vitruvian-core/issues/6115)) ([2defecf](https://github.com/VitruvianSoftware/vitruvian-core/commit/2defecf30c1593b64f366743b6fa51d5e2315b7a))

## [0.1.74](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.73...vitruvian-remote-v0.1.74) (2026-12-08)


### Features

* **vitruvian-remote:** wire Vitruvian A2UI trust catalog and macagent AG-UI SSE stream ([#6106](https://github.com/VitruvianSoftware/vitruvian-core/issues/6106)) ([c7a813f](https://github.com/VitruvianSoftware/vitruvian-core/commit/c7a813fb86e5255bb891ffc22176010628e4fb35))

## [0.1.73](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.72...vitruvian-remote-v0.1.73) (2026-12-08)


### Features

* **vitruvian-remote:** KDE Connect Slice 4 — input fallback, commands, SAF files, opt-in LAN ([#6089](https://github.com/VitruvianSoftware/vitruvian-core/issues/6089)) ([cf335ce](https://github.com/VitruvianSoftware/vitruvian-core/commit/cf335ce81a8b3f7867795831c4842512943ae893))

## [0.1.72](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.71...vitruvian-remote-v0.1.72) (2026-12-08)


### Features

* **vitruvian-remote:** KDE Connect Slice 3 media, presenter, volume, inhibit, lock ([#6082](https://github.com/VitruvianSoftware/vitruvian-core/issues/6082)) ([3966a64](https://github.com/VitruvianSoftware/vitruvian-core/commit/3966a647cf82820b505983e05413cc329219c1f3))

## [0.1.71](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.70...vitruvian-remote-v0.1.71) (2026-12-08)


### Features

* **vitruvian-remote:** KDE Connect Slice 2 Comms parity ([#6070](https://github.com/VitruvianSoftware/vitruvian-core/issues/6070)) ([6535e2e](https://github.com/VitruvianSoftware/vitruvian-core/commit/6535e2e91c674724b818b165ecda8b44126b146d))

## [0.1.70](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.69...vitruvian-remote-v0.1.70) (2026-12-08)


### Features

* **vitruvian-remote:** a settable form window, 90 s by default ([#6059](https://github.com/VitruvianSoftware/vitruvian-core/issues/6059)) ([72ed253](https://github.com/VitruvianSoftware/vitruvian-core/commit/72ed253210502722c2241ed7bcc29cb47d5da417))
* **vitruvian-remote:** add KDE Connect Slice 1 core continuity (share, clipboard, ping, ring, telemetry) ([#6032](https://github.com/VitruvianSoftware/vitruvian-core/issues/6032)) ([401d5d3](https://github.com/VitruvianSoftware/vitruvian-core/commit/401d5d3725a1beacde40dd77847544fa282aa671))

## [0.1.69](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.68...vitruvian-remote-v0.1.69) (2026-12-08)


### Features

* **vitruvian-remote:** add Hub WebView module, cast notification, and LAN fallback ([#6050](https://github.com/VitruvianSoftware/vitruvian-core/issues/6050)) ([31fbe82](https://github.com/VitruvianSoftware/vitruvian-core/commit/31fbe8252cd48e3c08e8bb16cc0dcbff10d0d035))

## [0.1.68](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.67...vitruvian-remote-v0.1.68) (2026-12-08)


### Features

* **vitruvian-remote:** add safe LAN mode, multi-phone bridge, and Hub proxy ([#6020](https://github.com/VitruvianSoftware/vitruvian-core/issues/6020)) ([21364dd](https://github.com/VitruvianSoftware/vitruvian-core/commit/21364ddfffe57678cdc5525728ee672bf2281556))
* **vitruvian-remote:** let the phone allow a screen to answer Claude ([#6030](https://github.com/VitruvianSoftware/vitruvian-core/issues/6030)) ([52a3189](https://github.com/VitruvianSoftware/vitruvian-core/commit/52a318955d5380c662ce3b343034cdf3d7c5bd6e))

## [0.1.67](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.66...vitruvian-remote-v0.1.67) (2026-12-07)


### Bug Fixes

* **vitruvian-remote:** give MCP forms and links 45 seconds on the phone ([#5988](https://github.com/VitruvianSoftware/vitruvian-core/issues/5988)) ([4e25ad5](https://github.com/VitruvianSoftware/vitruvian-core/commit/4e25ad51bd271e2c7a82ae5a4dbf61b0358daa98))

## [0.1.66](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.65...vitruvian-remote-v0.1.66) (2026-12-07)


### Features

* **vitruvian-remote:** remove the old Approve / Deny card from the phone ([#5971](https://github.com/VitruvianSoftware/vitruvian-core/issues/5971)) ([c1fe70d](https://github.com/VitruvianSoftware/vitruvian-core/commit/c1fe70d1a0dd7d84051a8eb951d5d0976e5c163a))

## [0.1.65](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.64...vitruvian-remote-v0.1.65) (2026-12-07)


### Features

* **vitruvian-remote:** open an MCP server's link from the phone ([#5967](https://github.com/VitruvianSoftware/vitruvian-core/issues/5967)) ([064b2c3](https://github.com/VitruvianSoftware/vitruvian-core/commit/064b2c3e7544ff6b03f3848adea554fe34ea8b82))

## [0.1.64](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.63...vitruvian-remote-v0.1.64) (2026-12-06)


### Features

* **vitruvian-remote:** answer Claude's questions, plans and forms on the phone ([#5945](https://github.com/VitruvianSoftware/vitruvian-core/issues/5945)) ([5d76415](https://github.com/VitruvianSoftware/vitruvian-core/commit/5d7641554552b1f3c66d28512e72ed211cb3a109))

## [0.1.63](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.62...vitruvian-remote-v0.1.63) (2026-12-06)


### Bug Fixes

* **vitruvian-remote:** let an MCP form wait for the phone at most 20 seconds ([#5934](https://github.com/VitruvianSoftware/vitruvian-core/issues/5934)) ([3b36c81](https://github.com/VitruvianSoftware/vitruvian-core/commit/3b36c811dc70fe1559f06a584b6cee8981a2375a))

## [0.1.62](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.61...vitruvian-remote-v0.1.62) (2026-12-05)


### Features

* **vitruvian-speaker:** keep the last 20 spoken AI-voice clips and let you flag one that sounded wrong ([#5901](https://github.com/VitruvianSoftware/vitruvian-core/issues/5901)) ([97aceed](https://github.com/VitruvianSoftware/vitruvian-core/commit/97aceedfdb994488ed1860163a47d2e6ff7f5f61))

## [0.1.61](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.60...vitruvian-remote-v0.1.61) (2026-12-05)


### Bug Fixes

* **vitruvian-remote:** clear a Claude question from the phone once it is answered on the Mac ([#5902](https://github.com/VitruvianSoftware/vitruvian-core/issues/5902)) ([2e8078a](https://github.com/VitruvianSoftware/vitruvian-core/commit/2e8078a35af15dbdd45ffba35d89700c0461562a))

## [0.1.60](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.59...vitruvian-remote-v0.1.60) (2026-12-05)


### Features

* **vitruvian-remote:** let the phone answer every Claude question as an A2UI screen ([#5880](https://github.com/VitruvianSoftware/vitruvian-core/issues/5880)) ([5a5d136](https://github.com/VitruvianSoftware/vitruvian-core/commit/5a5d136cbb0a6843ed7bdf76e9fa62f57d667d8b))

## [0.1.59](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.58...vitruvian-remote-v0.1.59) (2026-12-05)


### Bug Fixes

* **vitruvian-remote:** make answering Claude permission prompts from the phone work again ([#5874](https://github.com/VitruvianSoftware/vitruvian-core/issues/5874)) ([cb17f51](https://github.com/VitruvianSoftware/vitruvian-core/commit/cb17f5177f8c7a0982f1f96e9a876bdca2a901d7))

## [0.1.58](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.57...vitruvian-remote-v0.1.58) (2026-12-04)


### Bug Fixes

* **vitruvian-remote:** rebuild Mac extension with VitruvianToolKit autoreleasepool fix ([#5869](https://github.com/VitruvianSoftware/vitruvian-core/issues/5869)) ([79ced60](https://github.com/VitruvianSoftware/vitruvian-core/commit/79ced6051010fed5a46583a4419015139edbd384))
* **vitruvian-remote:** send Claude's questions and plans straight to the Mac dialog ([#5871](https://github.com/VitruvianSoftware/vitruvian-core/issues/5871)) ([057dafd](https://github.com/VitruvianSoftware/vitruvian-core/commit/057dafd30c1359f93f3e44b8ab3a44ab89e900b0))

## [0.1.57](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.56...vitruvian-remote-v0.1.57) (2026-12-03)


### Features

* **vitruvian-speaker:** read Codex replies aloud ([#5753](https://github.com/VitruvianSoftware/vitruvian-core/issues/5753)) ([38b6bc7](https://github.com/VitruvianSoftware/vitruvian-core/commit/38b6bc71998b8b93a01429c8178fcda20c864ad2))

## [0.1.56](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.55...vitruvian-remote-v0.1.56) (2026-11-20)


### Bug Fixes

* **vitruvian-remote:** reconnect to Google's speech engine after it restarts ([#5236](https://github.com/VitruvianSoftware/vitruvian-core/issues/5236)) ([d240a45](https://github.com/VitruvianSoftware/vitruvian-core/commit/d240a4551ca244eff71531ea1fa1c29dbee52357))

## [0.1.55](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.54...vitruvian-remote-v0.1.55) (2026-11-19)


### Features

* **vitruvian-remote:** pick the announcement voice in Phone Bridge ([#5195](https://github.com/VitruvianSoftware/vitruvian-core/issues/5195)) ([991b876](https://github.com/VitruvianSoftware/vitruvian-core/commit/991b8763ec11abfd948006b5e66350e4a4d5ef47))

## [0.1.54](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.53...vitruvian-remote-v0.1.54) (2026-11-19)


### Features

* **vitruvian-remote:** use ML Kit GenAI TTS for phone.speak with Android TTS fallback ([#5185](https://github.com/VitruvianSoftware/vitruvian-core/issues/5185)) ([894f63f](https://github.com/VitruvianSoftware/vitruvian-core/commit/894f63f03f301720e3410de9a18f40b9e9078e82))

## [0.1.53](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.52...vitruvian-remote-v0.1.53) (2026-11-19)


### Features

* **vitruvian-remote:** add 1h, 8h, and Always trust presets for Phone Bridge ([#5165](https://github.com/VitruvianSoftware/vitruvian-core/issues/5165)) ([fcbcf18](https://github.com/VitruvianSoftware/vitruvian-core/commit/fcbcf188ba6264d8243de32da21415efacc4a34a))

## [0.1.52](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.51...vitruvian-remote-v0.1.52) (2026-11-19)


### Bug Fixes

* **vitruvian-remote:** explain Play Protect verification blocks during updates ([#5155](https://github.com/VitruvianSoftware/vitruvian-core/issues/5155)) ([cdaf97d](https://github.com/VitruvianSoftware/vitruvian-core/commit/cdaf97d72ff84532212b7e38065b4df16083f975))

## [0.1.51](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.50...vitruvian-remote-v0.1.51) (2026-11-18)


### Bug Fixes

* **vitruvian-speaker:** prevent announcement audio and text clipping ([#5141](https://github.com/VitruvianSoftware/vitruvian-core/issues/5141)) ([c99a9f2](https://github.com/VitruvianSoftware/vitruvian-core/commit/c99a9f23a2e140c79a47c41a191fea4a3ab778a4))

## [0.1.50](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.49...vitruvian-remote-v0.1.50) (2026-11-18)


### Bug Fixes

* **vitruvian-remote:** keep Phone Bridge running past Android's time limit ([#5116](https://github.com/VitruvianSoftware/vitruvian-core/issues/5116)) ([a2ec912](https://github.com/VitruvianSoftware/vitruvian-core/commit/a2ec912f569f16634c62f7dac980f9c131e6b522))

## [0.1.49](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.48...vitruvian-remote-v0.1.49) (2026-11-18)


### Features

* **vitruvian-remote:** tell the Mac when the phone app is out of date ([#5124](https://github.com/VitruvianSoftware/vitruvian-core/issues/5124)) ([20da3b3](https://github.com/VitruvianSoftware/vitruvian-core/commit/20da3b3d328a5ec484a8d9206e1ea0d221db32bf))

## [0.1.48](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.47...vitruvian-remote-v0.1.48) (2026-11-18)


### Features

* **vitruvian-remote:** update the app from Settings, About ([#5113](https://github.com/VitruvianSoftware/vitruvian-core/issues/5113)) ([8c59df6](https://github.com/VitruvianSoftware/vitruvian-core/commit/8c59df6f46e1804884475d294a7160a09cb655aa))

## [0.1.47](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.46...vitruvian-remote-v0.1.47) (2026-11-18)


### Bug Fixes

* **vitruvian-remote:** log when the phone link opens and closes, and each phone-say outcome ([#5110](https://github.com/VitruvianSoftware/vitruvian-core/issues/5110)) ([565eb3c](https://github.com/VitruvianSoftware/vitruvian-core/commit/565eb3c048aecda52b0558274315548cc80a91a9))

## [0.1.46](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.45...vitruvian-remote-v0.1.46) (2026-11-16)


### Bug Fixes

* **sentry:** move the Android apps to Sentry 8 with one shared privacy setup ([#4943](https://github.com/VitruvianSoftware/vitruvian-core/issues/4943)) ([f153432](https://github.com/VitruvianSoftware/vitruvian-core/commit/f1534323d3583750e71fc7506541e8d20ea8790f))

## [0.1.45](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.44...vitruvian-remote-v0.1.45) (2026-11-16)


### Bug Fixes

* **vitruvian-remote:** say the crash server doesn't store IP addresses ([#4927](https://github.com/VitruvianSoftware/vitruvian-core/issues/4927)) ([4836923](https://github.com/VitruvianSoftware/vitruvian-core/commit/4836923d02edbf5e345a8c36ef8a0390b79c3b14))

## [0.1.44](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.43...vitruvian-remote-v0.1.44) (2026-11-16)


### Bug Fixes

* **vitruvian-remote:** say Mac helper in the extension's description and commands ([#4925](https://github.com/VitruvianSoftware/vitruvian-core/issues/4925)) ([9d0211a](https://github.com/VitruvianSoftware/vitruvian-core/commit/9d0211a9f592779c97711dbdb14cf9cca46ca15d))

## [0.1.43](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.42...vitruvian-remote-v0.1.43) (2026-11-16)


### Bug Fixes

* **vitruvian-remote:** call it the Mac helper on the Mac too ([#4918](https://github.com/VitruvianSoftware/vitruvian-core/issues/4918)) ([666833c](https://github.com/VitruvianSoftware/vitruvian-core/commit/666833cb5b71597996191839c29ba2934fb07d41))

## [0.1.42](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.41...vitruvian-remote-v0.1.42) (2026-11-15)


### Features

* **vitruvian-remote:** honest offline state, real first run, About and Donate ([#4906](https://github.com/VitruvianSoftware/vitruvian-core/issues/4906)) ([d1ddc70](https://github.com/VitruvianSoftware/vitruvian-core/commit/d1ddc70e3801acd40ecbd43cbbffdc46082e22d1))

## [0.1.41](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.40...vitruvian-remote-v0.1.41) (2026-11-15)


### Bug Fixes

* **vitruvian-remote:** readable light theme, accessibility, foldable dock and in-context Bluetooth ([#4900](https://github.com/VitruvianSoftware/vitruvian-core/issues/4900)) ([ca3cfab](https://github.com/VitruvianSoftware/vitruvian-core/commit/ca3cfab851839f85f14b7ad5ba7e89a94a4ad799))

## [0.1.40](https://github.com/VitruvianSoftware/vitruvian-core/compare/vitruvian-remote-v0.1.39...vitruvian-remote-v0.1.40) (2026-11-14)


### Bug Fixes

* **brand:** Vitruvian GitHub, TV and Remote names, and a folder layout that says what kind of app each is ([#4709](https://github.com/VitruvianSoftware/vitruvian-core/issues/4709)) ([07b0bc4](https://github.com/VitruvianSoftware/vitruvian-core/commit/07b0bc4649716483b49411f7f0c5415ef7ead503))

## [0.1.39](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.38...android-remote-v0.1.39) (2026-11-13)


### Bug Fixes

* **android-remote:** keep the Speaker module and its settings when a phone updates past the rename ([#4703](https://github.com/VitruvianSoftware/vitruvian-core/issues/4703)) ([a5dc09c](https://github.com/VitruvianSoftware/vitruvian-core/commit/a5dc09ca09f0dd7579e59efaf3b2a363c9119080))

## [0.1.38](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.37...android-remote-v0.1.38) (2026-11-13)


### Bug Fixes

* **vitruvian-atrium:** keep the bundle id com.vitruviansoftware.vitruvian through the rename ([#4668](https://github.com/VitruvianSoftware/vitruvian-core/issues/4668)) ([6438d01](https://github.com/VitruvianSoftware/vitruvian-core/commit/6438d01ac2a243b361f1aa34cec2fecb7970ee4e))

## [0.1.37](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.36...android-remote-v0.1.37) (2026-11-12)


### Features

* **android-remote:** every Home Speaker option on the phone, with checks that stop them drifting ([#4634](https://github.com/VitruvianSoftware/vitruvian-core/issues/4634)) ([354cabf](https://github.com/VitruvianSoftware/vitruvian-core/commit/354cabf056119f83307f0afbc96581860bc5ed85))

## [0.1.36](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.35...android-remote-v0.1.36) (2026-11-12)


### Features

* **home-speaker:** say which app and session an announcement came from ([#4601](https://github.com/VitruvianSoftware/vitruvian-core/issues/4601)) ([5944efe](https://github.com/VitruvianSoftware/vitruvian-core/commit/5944efe12b8bef371d8ae58c521f3d2fc15508a1))

## [0.1.35](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.34...android-remote-v0.1.35) (2026-11-12)


### Bug Fixes

* **android-remote:** ask for notifications only when a feature needs them, not at first launch ([#4604](https://github.com/VitruvianSoftware/vitruvian-core/issues/4604)) ([ca2ea8c](https://github.com/VitruvianSoftware/vitruvian-core/commit/ca2ea8c8252c48b2efd50dace7ad3098cca09801))

## [0.1.34](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.33...android-remote-v0.1.34) (2026-11-10)


### Features

* **android-remote:** the phone shows Home Speaker's own wording, choices and limits ([#4565](https://github.com/VitruvianSoftware/vitruvian-core/issues/4565)) ([4e7b499](https://github.com/VitruvianSoftware/vitruvian-core/commit/4e7b499f4bce53f735471200ec20384b3fb28d80))

## [0.1.33](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.32...android-remote-v0.1.33) (2026-11-10)


### Features

* **android-remote:** the Mac helper asks Home Speaker for its settings instead of editing its files ([#4557](https://github.com/VitruvianSoftware/vitruvian-core/issues/4557)) ([b8e95a4](https://github.com/VitruvianSoftware/vitruvian-core/commit/b8e95a4b49fd5fab8c22db3ebe2333701e77f475))

## [0.1.32](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.31...android-remote-v0.1.32) (2026-11-10)


### Bug Fixes

* **android-remote:** usability fixes from acceptance testing ([#4542](https://github.com/VitruvianSoftware/vitruvian-core/issues/4542)) ([b5c83a6](https://github.com/VitruvianSoftware/vitruvian-core/commit/b5c83a6b2a6a480f07b87c6c7994565198b833cd))

## [0.1.31](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.30...android-remote-v0.1.31) (2026-11-10)


### Features

* **android-remote:** finish HomeSpeaker setup from the phone, and show HomeSpeaker on extension-only Macs ([#4520](https://github.com/VitruvianSoftware/vitruvian-core/issues/4520)) ([e0e9e72](https://github.com/VitruvianSoftware/vitruvian-core/commit/e0e9e729cd4a866ebcc23faa521ea4c6b4bb8777))

## [0.1.30](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.29...android-remote-v0.1.30) (2026-11-10)


### Features

* **home-speaker,android-remote:** snooze 30 min, and announcements as phone notifications ([#4515](https://github.com/VitruvianSoftware/vitruvian-core/issues/4515)) ([eae9b23](https://github.com/VitruvianSoftware/vitruvian-core/commit/eae9b230b4c42b056ff1897e16853706d8fa672d))

## [0.1.29](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.28...android-remote-v0.1.29) (2026-11-10)


### Bug Fixes

* **android-remote:** Mac agent matches HomeSpeaker — real version, Antigravity/OpenCode hooks, Google Chat access, door ([#4495](https://github.com/VitruvianSoftware/vitruvian-core/issues/4495)) ([9dbc605](https://github.com/VitruvianSoftware/vitruvian-core/commit/9dbc605483603ab3a2678753f472ccca1d033df7))
* **android-remote:** reach OAuth setup, wire install guide, drop dead modules ([#4494](https://github.com/VitruvianSoftware/vitruvian-core/issues/4494)) ([3c372f4](https://github.com/VitruvianSoftware/vitruvian-core/commit/3c372f4d77f3ddf04fc1104f30c7dff6160a23a7))

## [0.1.28](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.27...android-remote-v0.1.28) (2026-11-10)


### Bug Fixes

* **design-system-android:** screen-reader labels and 44 dp touch targets ([#4469](https://github.com/VitruvianSoftware/vitruvian-core/issues/4469)) ([5e2590c](https://github.com/VitruvianSoftware/vitruvian-core/commit/5e2590cff5ee59a7ebbd82c893556c32d3d80208))

## [0.1.27](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.26...android-remote-v0.1.27) (2026-11-10)


### Features

* **android-remote:** HomeSpeaker Now controls, a Speaker mute tile, and clearer names ([#4479](https://github.com/VitruvianSoftware/vitruvian-core/issues/4479)) ([8813db0](https://github.com/VitruvianSoftware/vitruvian-core/commit/8813db052d608ca3d6e5c75a4b1b19aa1c6548bf))

## [0.1.26](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.25...android-remote-v0.1.26) (2026-11-10)


### Bug Fixes

* **android-remote:** HomeSpeaker matches the Mac app, TV controls work, quiet hours use local time ([#4471](https://github.com/VitruvianSoftware/vitruvian-core/issues/4471)) ([d62c5f2](https://github.com/VitruvianSoftware/vitruvian-core/commit/d62c5f22abfa02054ac4756aac68f6a002b19285))

## [0.1.25](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.24...android-remote-v0.1.25) (2026-11-03)


### Features

* **home-speaker, android-remote:** Courier beside Beeper on HomeSpeaker's pages and the remote ([#4286](https://github.com/VitruvianSoftware/vitruvian-core/issues/4286)) ([7cf761a](https://github.com/VitruvianSoftware/vitruvian-core/commit/7cf761a046d1b0580145ff7873e326e0218a9ef3))

## [0.1.24](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.23...android-remote-v0.1.24) (2026-11-03)


### Bug Fixes

* **android-remote:** only ask the Mac for data the user can see ([#4275](https://github.com/VitruvianSoftware/vitruvian-core/issues/4275)) ([309ea15](https://github.com/VitruvianSoftware/vitruvian-core/commit/309ea15ac7f62818f160ecf6bd35f6422f9c62ec))
* **android-remote:** parse JSON strings in linear time so the agent stops pegging the CPU ([#4277](https://github.com/VitruvianSoftware/vitruvian-core/issues/4277)) ([13fb66f](https://github.com/VitruvianSoftware/vitruvian-core/commit/13fb66f6f0c716c42518daea8a1fcfe3deefa37f))
* **android-remote:** read CPU counters in-process instead of starting top every few seconds ([#4280](https://github.com/VitruvianSoftware/vitruvian-core/issues/4280)) ([7e1d9b9](https://github.com/VitruvianSoftware/vitruvian-core/commit/7e1d9b9acf8c52b7d284c657eaf0d631e98d40a3))

## [0.1.23](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.22...android-remote-v0.1.23) (2026-11-02)


### Bug Fixes

* **android-remote:** cache the macOS voice list so the agent stops pegging the CPU ([#4263](https://github.com/VitruvianSoftware/vitruvian-core/issues/4263)) ([35e02f4](https://github.com/VitruvianSoftware/vitruvian-core/commit/35e02f48a58b1ca5b5445b8d17805be6ae7dc4f0))

## [0.1.22](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.21...android-remote-v0.1.22) (2026-10-29)


### Features

* **android-remote:** say plainly when the phone is not paired and give a one-tap fix ([#4063](https://github.com/VitruvianSoftware/vitruvian-core/issues/4063)) ([536cf73](https://github.com/VitruvianSoftware/vitruvian-core/commit/536cf73db36f726cafad03c9fb244de8afe4ad5f))

## [0.1.21](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.20...android-remote-v0.1.21) (2026-10-24)


### Features

* **home-speaker:** add James custom voice to built-in voice list ([#3791](https://github.com/VitruvianSoftware/vitruvian-core/issues/3791)) ([2c71956](https://github.com/VitruvianSoftware/vitruvian-core/commit/2c719562aa800855604eac8ba13cbd9fd1aa57da))

## [0.1.20](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.19...android-remote-v0.1.20) (2026-10-24)


### Features

* **home-speaker:** add Freeman custom voice and fix extension custom voice picker ([#3787](https://github.com/VitruvianSoftware/vitruvian-core/issues/3787)) ([9c0cfcc](https://github.com/VitruvianSoftware/vitruvian-core/commit/9c0cfcc8811d221bcef3f1513a218c2b76c058ee))

## [0.1.19](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.18...android-remote-v0.1.19) (2026-10-24)


### Bug Fixes

* **android-remote:** fix HomeSpeaker control actions, discovery clobber, and status ([#3778](https://github.com/VitruvianSoftware/vitruvian-core/issues/3778)) ([ee30f56](https://github.com/VitruvianSoftware/vitruvian-core/commit/ee30f56f292e14d7a1679f63ac5e322f134968bc))

## [0.1.18](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.17...android-remote-v0.1.18) (2026-10-24)


### Features

* **android-remote:** add Sony TV ADB reconnect button and unauthorized guidance ([#3776](https://github.com/VitruvianSoftware/vitruvian-core/issues/3776)) ([4e5e4e3](https://github.com/VitruvianSoftware/vitruvian-core/commit/4e5e4e3a8360524f2ead5f0f58138c2d412e14ab))

## [0.1.17](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.16...android-remote-v0.1.17) (2026-10-24)


### Bug Fixes

* **android-remote:** make dropdown option sheets respect safe area and scroll when needed ([#3768](https://github.com/VitruvianSoftware/vitruvian-core/issues/3768)) ([014a77f](https://github.com/VitruvianSoftware/vitruvian-core/commit/014a77f0620bed056fd0e672eb53cb370f27a141))

## [0.1.16](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.15...android-remote-v0.1.16) (2026-10-23)


### Features

* **android-remote:** add Sony Google TV remote module over wireless ADB ([#3740](https://github.com/VitruvianSoftware/vitruvian-core/issues/3740)) ([e6bec40](https://github.com/VitruvianSoftware/vitruvian-core/commit/e6bec405e2e735cfce6b6833d5366af9156fbc28))

## [0.1.15](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.14...android-remote-v0.1.15) (2026-10-22)


### Features

* **android-remote:** replace on/off buttons with inline switches and compact row controls ([#3700](https://github.com/VitruvianSoftware/vitruvian-core/issues/3700)) ([ba0d77c](https://github.com/VitruvianSoftware/vitruvian-core/commit/ba0d77c844f96ffd1d2cdd451353b126f3fc1e00))

## [0.1.14](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.13...android-remote-v0.1.14) (2026-10-22)


### Features

* **android-remote:** achieve full HomeSpeaker configuration parity with desktop extension ([#3694](https://github.com/VitruvianSoftware/vitruvian-core/issues/3694)) ([f1edf9b](https://github.com/VitruvianSoftware/vitruvian-core/commit/f1edf9b267600915373668f577dad736131b4a7e))

## [0.1.13](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.12...android-remote-v0.1.13) (2026-10-21)


### Features

* **android-remote:** streamline HomeSpeaker UI with dropdowns and progressive disclosure ([#3671](https://github.com/VitruvianSoftware/vitruvian-core/issues/3671)) ([eeb8735](https://github.com/VitruvianSoftware/vitruvian-core/commit/eeb87356c2a8861a88026e25d1e9152602898f79))

## [0.1.12](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.11...android-remote-v0.1.12) (2026-10-21)


### Features

* **android-remote:** add phone announcement output, media pause, and headphone gate ([#3622](https://github.com/VitruvianSoftware/vitruvian-core/issues/3622)) ([d8cefee](https://github.com/VitruvianSoftware/vitruvian-core/commit/d8cefeee4bf1451e257a8fc494dd7292f8b4d38d))

## [0.1.11](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.10...android-remote-v0.1.11) (2026-10-21)


### Features

* **android-remote:** add Beeper network filters and chat monitor parity ([#3618](https://github.com/VitruvianSoftware/vitruvian-core/issues/3618)) ([341abcb](https://github.com/VitruvianSoftware/vitruvian-core/commit/341abcb698a410749db19a019161a94d86ab78fe))

## [0.1.10](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.9...android-remote-v0.1.10) (2026-10-20)


### Features

* **android-remote:** honor speaker_door.json and add Gemini TTS and style parity ([#3597](https://github.com/VitruvianSoftware/vitruvian-core/issues/3597)) ([fffb084](https://github.com/VitruvianSoftware/vitruvian-core/commit/fffb0844922eaa8b05a4de36d599ca8dbc16bd05))

## [0.1.9](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.8...android-remote-v0.1.9) (2026-10-20)


### Features

* **home-speaker:** support OpenCode coding agent announcements ([#3535](https://github.com/VitruvianSoftware/vitruvian-core/issues/3535)) ([1553080](https://github.com/VitruvianSoftware/vitruvian-core/commit/15530804a3efa1d7e58475977dfd7009cdb14c20))

## [0.1.8](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.7...android-remote-v0.1.8) (2026-10-19)


### Features

* **android-remote:** every settings section on one page ([#3496](https://github.com/VitruvianSoftware/vitruvian-core/issues/3496)) ([074870c](https://github.com/VitruvianSoftware/vitruvian-core/commit/074870cddf84f326cae7e410e235cfce10e7b3c8))

## [0.1.7](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.6...android-remote-v0.1.7) (2026-10-17)


### Features

* **android-remote:** HomeSpeaker per-source switches and tap to replay ([#3449](https://github.com/VitruvianSoftware/vitruvian-core/issues/3449)) ([c987304](https://github.com/VitruvianSoftware/vitruvian-core/commit/c987304a6ff54d13c3f9e812496822c50e538baa))

## [0.1.6](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.5...android-remote-v0.1.6) (2026-10-17)


### Features

* **vitruvian:** keep Dynamic Island Tools grid to tools without an island panel ([#3434](https://github.com/VitruvianSoftware/vitruvian-core/issues/3434)) ([573d91b](https://github.com/VitruvianSoftware/vitruvian-core/commit/573d91b968509913b99b24c132749d92b52b7aad))

## [0.1.5](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.4...android-remote-v0.1.5) (2026-10-16)


### Features

* **android-remote:** the release publishes the Mac extension as a tool zip ([#3386](https://github.com/VitruvianSoftware/vitruvian-core/issues/3386)) ([f7abed7](https://github.com/VitruvianSoftware/vitruvian-core/commit/f7abed7a8e6b791baabed51fc85aac20102108cf))

## [0.1.4](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.3...android-remote-v0.1.4) (2026-10-16)


### Features

* **android-remote:** add self-contained Vitruvian Remote extension and standalone coexistence ([#3348](https://github.com/VitruvianSoftware/vitruvian-core/issues/3348)) ([b0a22bd](https://github.com/VitruvianSoftware/vitruvian-core/commit/b0a22bda06aab485c502ff818bc9151c516e7e95))

## [0.1.3](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.2...android-remote-v0.1.3) (2026-10-14)


### Features

* **remote:** update adaptive launcher icon and desktop Icon Composer mark to Golden-Datum V ([#3273](https://github.com/VitruvianSoftware/vitruvian-core/issues/3273)) ([331a4be](https://github.com/VitruvianSoftware/vitruvian-core/commit/331a4be33605f40791246ab2d082920535cc000d))

## [0.1.2](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.1...android-remote-v0.1.2) (2026-10-10)


### Features

* **remote:** add vanity APK download redirect and update distribution docs ([#3051](https://github.com/VitruvianSoftware/vitruvian-core/issues/3051)) ([0c5643e](https://github.com/VitruvianSoftware/vitruvian-core/commit/0c5643e63f534faf7ae60e25a46fd7915934c457))

## [0.1.1](https://github.com/VitruvianSoftware/vitruvian-core/compare/android-remote-v0.1.0...android-remote-v0.1.1) (2026-10-10)


### Features

* **android-remote:** answer Claude Code permission prompts from the phone ([#2518](https://github.com/VitruvianSoftware/vitruvian-core/issues/2518)) ([0611dbc](https://github.com/VitruvianSoftware/vitruvian-core/commit/0611dbc51274ef623a80c658b60104fc68f8295f))
* **android-remote:** Antigravity sessions and prompts from the phone ([#2533](https://github.com/VitruvianSoftware/vitruvian-core/issues/2533)) ([e375dd7](https://github.com/VitruvianSoftware/vitruvian-core/commit/e375dd7dcf54ba9da1d187b02e710f696dbc0c1e))
* **home-speaker:** speak announcements on this Mac too, with a natural voice ([#2536](https://github.com/VitruvianSoftware/vitruvian-core/issues/2536)) ([81941cc](https://github.com/VitruvianSoftware/vitruvian-core/commit/81941cc5e974156a1b3f7c763f024a426466925b))
* **remote:** pair a phone by scanning a QR code ([#2542](https://github.com/VitruvianSoftware/vitruvian-core/issues/2542)) ([84ed062](https://github.com/VitruvianSoftware/vitruvian-core/commit/84ed0627bc4a6574c6a3218ac8edced65c90a28e))
* **remote:** Vitruvian Remote menu bar app for the Mac agent ([#2541](https://github.com/VitruvianSoftware/vitruvian-core/issues/2541)) ([e69e99d](https://github.com/VitruvianSoftware/vitruvian-core/commit/e69e99d7f5333127b36a84d233c5aaa34db9a0a2))
* **remote:** wire up release-please and distribution pipeline for android-remote ([#3040](https://github.com/VitruvianSoftware/vitruvian-core/issues/3040)) ([d92793d](https://github.com/VitruvianSoftware/vitruvian-core/commit/d92793d89c26051da1e9170cb54baf281807c867))


### Bug Fixes

* **android-remote:** honest disk and battery readings, and a tidier phone UI ([#2515](https://github.com/VitruvianSoftware/vitruvian-core/issues/2515)) ([ff07508](https://github.com/VitruvianSoftware/vitruvian-core/commit/ff07508504daf804d36c6f9569a534f088fea37c))
* **android-remote:** Remote buttons stopped working after the app came back from the background ([#2516](https://github.com/VitruvianSoftware/vitruvian-core/issues/2516)) ([c8f7a05](https://github.com/VitruvianSoftware/vitruvian-core/commit/c8f7a0506f7b97ece7caa12af4e7c59795088241))
* **remote:** QR pairing failed on two real bugs, found on the devices ([#2545](https://github.com/VitruvianSoftware/vitruvian-core/issues/2545)) ([b7905c2](https://github.com/VitruvianSoftware/vitruvian-core/commit/b7905c2d190329af9afd679ed961374de207b292))

## 0.1.0 (2026-10-10)

### Features

* **remote:** initial Vitruvian Remote Android app with foldable support, Bluetooth HID, macagent Tailscale daemon, and system dashboards
