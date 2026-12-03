# Wyndial UIAccess releases

Wyndial has an optional UIAccess build for keyboard switching while elevated applications have focus. The ordinary portable and per-user installer builds use asInvoker with uiAccess=false. The UIAccess app uses asInvoker with uiAccess=true. Windows requires a trusted signature and a protected installation location.

## Build and signing order

1. Run build-uiaccess.ps1 -Stage App on Windows with Rust, MSVC Build Tools, and the Windows SDK.
2. Sign dist/uiaccess/Wyndial.exe using the approved SignPath project and policy.
3. Run build-uiaccess.ps1 -Stage Installer -SignedApp <signed-Wyndial.exe>. The script verifies the app's product identity, UIAccess manifest, and trusted Authenticode signature before embedding the exact signed bytes.
4. Sign dist/uiaccess/Wyndial-UIAccess-Setup.exe.
5. Run scripts/Test-Release.ps1 -AppPath <signed-Wyndial.exe> -SetupPath <signed-setup.exe> -UiAccess -RequireSignature.
6. Publish the verified signed installer.

The UIAccess installer requests administrator approval and installs into the Windows-known Program Files folder under Wyndial. It uses the existing per-user startup and uninstall registration identity. It provides shortcuts for the installing user. Start Wyndial from the Start Menu after setup so it starts from the user's shell. The UIAccess installer does not automatically launch a child from its elevated setup process.

The settings directory retains the legacy RadialAltTab name. Existing configuration, pinned apps, and single-instance/window identifiers are shared with previous releases. Exit the existing instance before launching a UIAccess build. When upgrading across installer locations, use the new shortcut. Installation with credentials for another user requires separate validation because per-user registrations follow that account.

Unsigned UIAccess candidates are build artifacts that Windows may refuse to launch. The standard build is available for ordinary use while trusted signing is pending.

## SignPath enrollment and workflow configuration

The Foundation application is subject to review, including project reputation and suitability of the requested UIAccess use. Acceptance and certificate access have not yet been confirmed. The public policy in README describes the planned process without claiming an active sponsorship.

After approval, configure the SignPath GitHub integration and these repository variables with the actual values supplied by SignPath.

- SIGNPATH_ORGANIZATION_ID
- SIGNPATH_PROJECT_SLUG
- SIGNPATH_SIGNING_POLICY_SLUG
- SIGNPATH_APP_ARTIFACT_CONFIGURATION
- SIGNPATH_SETUP_ARTIFACT_CONFIGURATION

Store the submitter API token in the SIGNPATH_API_TOKEN GitHub Actions secret. The app artifact configuration must accept a ZIP containing Wyndial.exe. The installer configuration must accept a ZIP containing Wyndial-UIAccess-Setup.exe. Enforce the Wyndial product identity and expected version in SignPath. Use a signing policy that requires maintainer approval for each release.

Run the Signed UIAccess installer workflow manually. It checks configuration, tests the app, uploads the candidate, waits for app signing, builds the installer from the verified signed app, waits for installer signing, and verifies both signatures and manifests. Its final artifact contains the signed installer. It requires GitHub-hosted Windows runners. Signing requests cannot complete until the external project and policy are configured.

The standard Build & Release workflow continues to produce unsigned standard artifacts.

## Verification before distribution

The manifest/signature check verifies file resources and trust without launching either executable. The initial acceptance check failed on the old executable because it had no embedded UIAccess manifest. A complete UIAccess validation additionally requires the actual trusted-signed build installed in Program Files.

On a Windows test machine, approve installation and launch Wyndial from the Start Menu. Check TokenUIAccess using GetTokenInformation, test the configured hotkey with both ordinary and elevated application windows focused, and verify cancellation, selection, pins, startup, settings, and uninstall. Confirm pinned app launches have the intended privileges. Check the configured Windows versions and display layouts. UAC's separate secure desktop requires its own security context.

References

- https://learn.microsoft.com/en-us/windows/win32/sbscs/application-manifests
- https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-securityoverview
- https://docs.signpath.io/trusted-build-systems/github
- https://signpath.org/terms
