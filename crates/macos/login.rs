//! Opening the application at login.

use objc2_service_management::{SMAppService, SMAppServiceStatus};
use thiserror::Error;

/// macOS refused to change the login item.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct LoginError(String);

/// Whether the application opens at login.
pub fn opens_at_login() -> bool {
    // SAFETY: Reading the status of the main application has no requirements.
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

/// Add or remove the login item. macOS may ask the user to approve it.
///
/// # Errors
///
/// Fails with the explanation of macOS, for example outside a bundle.
pub fn set_opens_at_login(on: bool) -> Result<(), LoginError> {
    // SAFETY: Both calls act on the running application bundle and report any
    // problem, such as running outside a bundle, as an error.
    let result = unsafe {
        let service = SMAppService::mainAppService();
        if on {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    result.map_err(|error| LoginError(error.localizedDescription().to_string()))
}
