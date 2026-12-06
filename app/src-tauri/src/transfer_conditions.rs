//! Device conditions that decide whether the transfer queue may start a job.
//!
//! Rust port of `app/src/services/androidTransferPolicy.ts`, so the backend
//! queue can enforce it once Android runs `transfer_engine`. Desktop reports
//! no device conditions and is never blocked here.

use crate::commands::AndroidTransferEnvironment;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const STORAGE_SAFETY_MARGIN_BYTES: f64 = 256.0 * 1024.0 * 1024.0;

/// The user's Android transfer settings (`android*` keys in settings.json).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceTransferRules {
    pub wifi_only: bool,
    pub allow_roaming: bool,
    pub require_charging: bool,
    pub pause_on_low_battery: bool,
    pub minimum_free_storage_gb: f64,
}

impl Default for DeviceTransferRules {
    /// Same values as `app/src/config/defaultSettings.ts`.
    fn default() -> Self {
        Self {
            wifi_only: false,
            allow_roaming: false,
            require_charging: false,
            pause_on_low_battery: true,
            minimum_free_storage_gb: 2.0,
        }
    }
}

impl DeviceTransferRules {
    /// Reads the rules from a settings object; a missing or mistyped key keeps its default.
    pub fn from_settings(settings: &serde_json::Value) -> Self {
        let defaults = Self::default();
        let flag = |key: &str, fallback| settings[key].as_bool().unwrap_or(fallback);
        Self {
            wifi_only: flag("androidWifiOnlyTransfers", defaults.wifi_only),
            allow_roaming: flag("androidAllowRoaming", defaults.allow_roaming),
            require_charging: flag("androidRequireCharging", defaults.require_charging),
            pause_on_low_battery: flag("androidPauseOnLowBattery", defaults.pause_on_low_battery),
            minimum_free_storage_gb: settings["androidMinimumFreeStorageGb"]
                .as_f64()
                .unwrap_or(defaults.minimum_free_storage_gb),
        }
    }
}

/// What the platform currently reports, together with the user's rules.
#[derive(Debug, Clone)]
pub struct DeviceConditions {
    pub environment: AndroidTransferEnvironment,
    pub rules: DeviceTransferRules,
}

impl DeviceConditions {
    /// Why a job needing `required_download_bytes` of free storage must wait,
    /// or `None` when it may start. Checks run in the same order as the TS policy.
    pub fn block_reason(&self, required_download_bytes: u64) -> Option<&'static str> {
        let environment = &self.environment;
        let rules = &self.rules;
        if !environment.connected {
            return Some("Waiting for a network connection");
        }
        if rules.wifi_only && environment.metered {
            return Some("Waiting for an unmetered Wi-Fi connection");
        }
        if !rules.allow_roaming && environment.roaming {
            return Some("Transfers are paused while roaming");
        }
        if rules.require_charging && !environment.charging {
            return Some("Waiting for the device to charge");
        }
        if rules.pause_on_low_battery && environment.battery_low && !environment.charging {
            return Some("Transfers are paused while the battery is low");
        }
        if environment.storage_low {
            return Some("Android reports that device storage is low");
        }
        // f64::max drops NaN, so a corrupt setting still keeps the 0.25 GiB floor.
        let reserve = rules.minimum_free_storage_gb.max(0.25) * GIB;
        let required = required_download_bytes as f64 + STORAGE_SAFETY_MARGIN_BYTES;
        if (environment.free_bytes as f64) < reserve.max(required) {
            return Some("Not enough free storage for this transfer");
        }
        None
    }
}
