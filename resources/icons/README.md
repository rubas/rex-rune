# Rex application icon

These PNGs are the icon of the official Rex app for macOS, version 1.0.2.
They are taken unchanged from the embedded `ic11` (32px), `ic07` (128px) and `ic13`
(256px) representations of `App Icon.icns`. Colours, transparency, padding and
shadows are preserved. The icon has no badge. The Linux notification image, the
packaged desktop icons and the macOS bundle use these PNGs.

`rex.svg` is the default icon in Rex Rune. It takes the vector paths of the
head, eye and mouth from the Rex app's `Assets.car` and places them on a radial
gradient fitted to the official background picture. The glass edge and shadow
are drawn by hand. The five `rex-*.svg` files (`rex-bright.svg`,
`rex-twilight.svg`, `rex-vibe.svg`, `rex-shell.svg` and `rex-spookie.svg`) are
AI-generated vector recreations from a screenshot of the Rex app icon picker,
made with the prompt "Recreate this icons 1:1 into SVG".

`ios/App/AppIcon.icon` is an Icon Composer document rebuilt from the layers and
settings of `App Icon` in the same `Assets.car`. The three SVGs and the gradient
picture are unchanged except that the picture is saved as an 8-bit Display P3
PNG. It has the official light, dark and tinted looks.

**The underlying artwork belongs to Rex/Superlogical.** It is not original Rex Rune
artwork, and neither this repository's MIT license nor the dependencies' open-source
licenses cover that artwork. It is included only so the client can identify itself
as a client for Rex. If you redistribute or package Rex Rune, check that doing so is
acceptable to the icon's owner, or replace these files.

The client uses the selected SVG directly in Settings, About, first launch and empty
panes, and renders a 256 px PNG in memory for Rune's window icon API. Rex is the
default. On Linux, selecting a tile also updates the standard per-user launcher's
icon in the user's scalable `hicolor` theme; unmarked per-user launchers are updated
in place, while symlinks and custom icons are left alone. On a package install,
choosing a non-default icon creates a marked per-user override from the system
launcher that refreshes on icon changes and at startup, and choosing Rex removes it so the
package's own icon shows. KDE Plasma is notified to reload its icon theme through
`org.kde.KIconLoader.iconChanged(0)`. `scripts/install-desktop.sh` copies the
native-size PNG files into the user's `hicolor` icon theme under the application ID
`dev.shuv.rex-rune`.

Source ICNS SHA-256: `a0407a1799bb96c9bb74b731f284f24215fcd4a9eb57cda872a4d064cc5cc2fe`.

| PNG | SHA-256 |
| --- | --- |
| 32px | `9d06842f58b3a5b6bc3df09e2ff686dcc50bdf0b0b3ce3a1455ad764c6832718` |
| 128px | `5712eef3cd218cae1954b114cf4dcc699e47614cd4c9bf7a3336a09da18c0846` |
| 256px | `e9af6228e987291f82feb1169aebb2bd2eefff35bcf79bcc6db42b4587a1fa08` |

| SVG | SHA-256 |
| --- | --- |
| `rex.svg` | `8d68dfc27ef142641aabccaa9635955b0f60594daf2c3cb9802692974c01e11b` |
| `rex-bright.svg` | `75c4168959d5eba1c1bd336b30c34a5c9423c33ebb0d987c85b56d0bf2aef5b8` |
| `rex-shell.svg` | `c2e4288802dbac0b3ae773f929fbaf1a568d86af59784f450a4d624ed737dd7c` |
| `rex-spookie.svg` | `d12f1d0b461f8dad303da53328dbe2af065651599cf9a37762aa24985cadf6c8` |
| `rex-twilight.svg` | `e9ebbf2bd2614c5edd95ae5d297b20ccc86aac22e7f43d756331edc792ddcd06` |
| `rex-vibe.svg` | `d05312d743dce98473a9f61b054d78ea0e8fcd274a388ce8224d8eac0e4f7a35` |
