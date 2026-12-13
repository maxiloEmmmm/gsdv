//! Language and reading direction inherited by native Ant component scopes.

use crate::ConfigProvider;
use egui::{Context, Id, InnerResponse, Ui};

/// Temp-data key of the scoped [`RegionalSettings`].
const REGIONAL_SETTINGS: &str = "ant regional settings";
/// Temp-data key of the app-wide [`AntLocale`] set by [`AntLocale::apply`].
const APPLICATION_LOCALE: &str = "ant application locale";

/// Built-in language for component-owned text. Example: ZhCn translates pagination labels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AntLocale {
    /// United States English.
    #[default]
    EnUs,
    /// Simplified Chinese.
    ZhCn,
    /// Japanese.
    JaJp,
}

impl AntLocale {
    /// Read the nearest language in a widget. Example: an inner English scope overrides Chinese.
    pub fn current(ui: &Ui) -> Self {
        Self::current_context(ui.ctx())
    }

    /// Read the active language for a context-owned overlay. Example: Modal inherits its opener's scope.
    pub fn current_context(ctx: &Context) -> Self {
        RegionalSettings::current(ctx)
            .locale
            .or_else(|| ctx.data(|data| data.get_temp(Id::unique(APPLICATION_LOCALE))))
            .unwrap_or_default()
    }

    /// Apply the app language to every unscoped component. Example: an open Modal switches to Japanese with the settings page.
    pub fn apply(self, ctx: &Context) {
        ctx.data_mut(|data| data.insert_temp(Id::unique(APPLICATION_LOCALE), self));
        ctx.request_repaint();
    }

    /// Select the component's built-in wording. Example: Close → 閉じる in Japanese.
    pub(crate) fn text(
        self,
        english: &'static str,
        chinese: &'static str,
        japanese: &'static str,
    ) -> &'static str {
        match self {
            Self::EnUs => english,
            Self::ZhCn => chinese,
            Self::JaJp => japanese,
        }
    }
}

/// Inline reading direction. Example: a right-to-left Switch puts its checked thumb on the left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AntDirection {
    /// Inline content begins at the left.
    #[default]
    Ltr,
    /// Inline content begins at the right.
    Rtl,
}

impl AntDirection {
    /// Read the nearest explicit direction. Example: Rate uses this for half-star hit testing.
    pub fn current(ui: &Ui) -> Self {
        RegionalSettings::current(ui.ctx())
            .direction
            .unwrap_or_default()
    }
}

/// Partial language and direction overrides. Omitted settings inherit the enclosing provider.
#[derive(Clone, Copy, Debug, Default)]
pub struct RegionalSettings {
    /// Language for component-owned strings.
    pub locale: Option<AntLocale>,
    /// Reading direction for directional controls.
    pub direction: Option<AntDirection>,
}

impl RegionalSettings {
    /// Look up the currently applied settings. Example: outside a provider both values are absent.
    fn current(ctx: &Context) -> Self {
        ctx.data(|data| data.get_temp(Id::unique(REGIONAL_SETTINGS)))
            .unwrap_or_default()
    }
}

impl ConfigProvider {
    /// Render a themed subtree with regional overrides. Example: set Chinese here and override just the direction in a child.
    pub fn show_regional<R>(
        self,
        ui: &mut Ui,
        settings: RegionalSettings,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let id = Id::unique(REGIONAL_SETTINGS);
        let previous = ui.data_mut(|data| {
            let previous = data.get_temp::<RegionalSettings>(id);
            let parent = previous.unwrap_or_default();
            data.insert_temp(
                id,
                RegionalSettings {
                    locale: settings.locale.or(parent.locale),
                    direction: settings.direction.or(parent.direction),
                },
            );
            previous
        });
        let result = self.show(ui, content);
        ui.data_mut(|data| match previous {
            Some(settings) => {
                data.insert_temp(id, settings);
            }
            None => data.remove::<RegionalSettings>(id),
        });
        result
    }
}
