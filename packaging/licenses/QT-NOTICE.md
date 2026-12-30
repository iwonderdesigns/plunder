# Qt and Chromium in the macOS app

Plunder.app contains unmodified copies of the Qt 6 libraries, including Qt
WebEngine, in `Contents/Frameworks`. Plunder uses them under the GNU Lesser
General Public License version 3. The texts of that license and the GNU General
Public License version 3 it builds on are next to this file.

Qt is loaded as separate frameworks. You can replace them with your own
compatible build and sign the app again with `codesign --force --deep --sign -`.
Plunder places no restriction on modifying these libraries or on reverse
engineering to debug such modifications.

- Qt source: https://download.qt.io/official_releases/qt/
- Homebrew build recipes: https://github.com/Homebrew/homebrew-core
- Qt licensing: https://doc.qt.io/qt-6/licensing.html
- Qt WebEngine and Chromium notices: https://doc.qt.io/qt-6/qtwebengine-licensing.html
