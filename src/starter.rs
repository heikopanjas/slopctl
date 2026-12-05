//! The built-in starter catalog: `starter/` in the slopctl repository, published to slopctl.me
//!
//! Each release on `main` attaches `starter/` as one archive, and the website build serves it at
//! [`ARCHIVE_PATH`] below the site ([`GitHub::site_base`], injectable like every host). When the
//! site cannot be reached, the same folder is fetched from GitHub.

use crate::github::GitHub;

/// Where a built-in catalog is fetched from, and where to retry when that fails
#[derive(Debug)]
pub(crate) struct DefaultSource
{
    /// Folder inside the archive that holds the catalog
    pub path:     &'static str,
    /// GitHub tree URL of the same folder, tried when the archive cannot be fetched
    pub fallback: &'static str
}

impl DefaultSource
{
    /// The archive URL on the site `github` points at
    pub fn uri(&self, github: &GitHub) -> String
    {
        format!("{}{}", github.site_base, ARCHIVE_PATH)
    }
}

/// The starter archive below the site (one top-level directory holding `templates/` and `defaults/`)
const ARCHIVE_PATH: &str = "/starter/slopctl-starter.tar.gz";

/// The built-in template catalog
pub(crate) const TEMPLATES: DefaultSource = DefaultSource { path: "templates", fallback: "https://github.com/heikopanjas/slopctl/tree/main/starter/templates" };

/// The built-in agent and model defaults catalogs
pub(crate) const DEFAULTS: DefaultSource = DefaultSource { path: "defaults", fallback: "https://github.com/heikopanjas/slopctl/tree/main/starter/defaults" };
