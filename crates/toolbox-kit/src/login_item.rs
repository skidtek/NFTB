//! Lancement à l'ouverture de session via `SMAppService.mainApp`.

use objc2_service_management::{SMAppService, SMAppServiceStatus};

/// État du lancement automatique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginItem {
    Enabled,
    Disabled,
    /// Inscrit, mais l'utilisateur doit l'autoriser dans Réglages Système.
    RequiresApproval,
}

fn service() -> objc2::rc::Retained<SMAppService> {
    // SAFETY: méthode de classe sans précondition.
    unsafe { SMAppService::mainAppService() }
}

pub fn status() -> LoginItem {
    // SAFETY: simple accesseur.
    match unsafe { service().status() } {
        SMAppServiceStatus::Enabled => LoginItem::Enabled,
        SMAppServiceStatus::RequiresApproval => LoginItem::RequiresApproval,
        _ => LoginItem::Disabled,
    }
}

/// Active ou désactive le lancement automatique. Rend le code d'erreur en cas d'échec.
pub fn set_enabled(enabled: bool) -> Result<(), isize> {
    let service = service();
    // SAFETY: appels synchrones documentés, sans précondition.
    let result = unsafe {
        if enabled {
            service.registerAndReturnError()
        } else {
            service.unregisterAndReturnError()
        }
    };
    result.map_err(|error| error.code())
}

/// Ouvre Réglages Système → Général → Ouverture.
pub fn open_system_settings() {
    // SAFETY: méthode de classe sans précondition.
    unsafe { SMAppService::openSystemSettingsLoginItems() };
}
