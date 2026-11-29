QUAKE ANTHOLOGY - ICON ASSETS

The same transparent artwork is supplied in each platform's icon formats.

WINDOWS
windows/quake-anthology.ico
Contains 16, 24, 32, 48, 64, 128 and 256 pixel images.
Configure your compiler or application packager to embed this ICO as the
executable's icon resource. Copying an ICO beside the executable does not
configure that resource.

LINUX
linux/quake-anthology.png is a 1024 pixel PNG.
linux/hicolor/ contains PNGs at 16, 24, 32, 48, 64, 128, 256, 512 and 1024 pixels.
Install the appropriate hicolor directories in your package's standard icon
location and reference Icon=quake-anthology in the application's .desktop file.
A .desktop file can alternatively reference an installed PNG by absolute path.

MACOS
macos/quake-anthology.icns is a multi-resolution macOS icon, including Retina
representations up to 1024 pixels. Put it in the .app bundle's Contents/Resources
and set CFBundleIconFile to quake-anthology.icns in Contents/Info.plist when
using file-based icons. Xcode asset-catalog projects can import the source PNGs
into their AppIcon set instead.

macos/quake-anthology.iconset/ supplies all ten standard source PNGs: 16, 32,
128, 256 and 512 point icons, each at 1x and 2x. To regenerate the ICNS using
Apple's native tool, run this from the macos directory on a Mac:

  iconutil -c icns quake-anthology.iconset -o quake-anthology.icns

The supplied ICNS uses PNG-based representations. It includes 128, 256 and 512
point 1x images, plus 16, 32, 128, 256 and 512 point 2x images. macOS can choose
the best available representation where an exact one is absent. The complete
iconset also includes the dedicated 16 and 32 point 1x source images.

MASTER
master/quake-anthology.png is the original 1254 x 1254 transparent image.
All exports preserve the artwork and transparency; only sizing and encoding
have changed. The icon assets do not alter executable compatibility or install
themselves. Application-window icons may also need configuration in your
windowing library separately from the packaged application icon.

VALIDATION
PNG dimensions, alpha channels, ICO images, ICNS chunks and decoded images,
and ZIP integrity were checked locally. Native Windows and macOS application
bundles were not available for runtime verification.

REFERENCES
https://learn.microsoft.com/en-us/windows/win32/menurc/about-icons
https://specifications.freedesktop.org/icon-theme/latest/
https://specifications.freedesktop.org/desktop-entry/latest-single/
https://developer.apple.com/library/archive/documentation/GraphicsAnimation/Conceptual/HighResolutionOSX/Optimizing/Optimizing.html
https://developer.apple.com/library/archive/documentation/General/Reference/InfoPlistKeyReference/Articles/CoreFoundationKeys.html
