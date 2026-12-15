# Additional permission under GNU GPL version 3 section 7

Moth is licensed under the GNU General Public License version 3 only (see `LICENSE`). The copyright holder of
Moth, the Moth maintainer, Nenad Cvijanovic (GitHub `GetMoth`), adds the following permission under section 7 of that licence.

If you modify Moth, or any covered work, by linking or combining it with the Google Play services code
scanner client library (`com.google.android.gms:play-services-code-scanner`) and the Google Play services
libraries it depends on (or a modified version of those libraries), containing parts covered by the terms of
the Android Software Development Kit License Agreement and the Google APIs Terms of Service, the licensors of
Moth grant you additional permission to convey the resulting work. Corresponding Source for a non-source form
of such a combination shall not include the source code for the parts of those libraries used as well as
that of the covered work.

This permission covers only those libraries. The Android app uses them for one thing: scanning the pairing QR
code (`scanPairingCode` in `src-tauri/gen/android/app/src/main/java/app/getmoth/moth/MothPlugin.kt`). Typing
the pairing code works without them. The plan is to replace the scanner with an open one (CameraX and ZXing)
after the first release, after which this permission can be dropped.

You may remove this additional permission from your copy of Moth, or from any part of it, as section 7 of the
GPL allows. Contributions are accepted under the same terms (see `CONTRIBUTING.md` and `CLA.md`).
