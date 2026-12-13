mod form;
mod form_controlled;
mod form_list;
mod table;
mod table_filter;
mod table_selection;
mod transfer;
mod upload;
mod upload_options;

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::{Button, IconStyle, OfficialIcon, TextKind, typography};

pub(crate) use form::paint_form_feedback;
pub use form::{
    FormAction, FormFeedback, FormItemOptions, FormLabelTooltip, FormLayout, FormLayoutOptions,
    FormPresentation, FormRequiredMark, FormRequiredTag, form, form_actions, form_field,
    form_field_with, form_field_with_messages, form_input, form_input_item,
    form_input_item_presented, form_input_item_with_messages, form_input_with, form_with_layout,
};
pub use form_controlled::{
    AsyncFormField, AsyncFormOutput, AsyncFormState, ControlledForm, FormEvent, FormField,
    FormFieldChange, FormIssue, FormPathEditor, FormPathField, FormPathRule, FormPathSegment,
    FormPathState, FormProvider, FormProviderEvent, FormState, FormTrigger, FormValidationMode,
    FormValidationRequest, FormValue, form_paths, form_paths_with_actions,
};
pub use form_list::{FormList, FormListAction, FormListRow};
pub use table::{
    Table, TableColumn, TableColumnDisplay, TableColumnPin, TableExpansion, TableExpansionBehavior,
    TableHeaderGroup, TablePaginationPlacement, TablePresentation, TableRowHeights, TableRowIndex,
    TableRowMove, TableScrollAlignment, TableScrollTo, TableSelectionAction, TableSpan, TableState,
    TableSummary, TableSummaryCell, TableSummaryPlacement, TableSummaryRows, TableTree,
    TableUtilityColumns, TableVariableRows, TableViewport, TableViewportExpansion,
    TableViewportFeatures, TableViewportOutput, table_cell_ellipsis, table_editable_text,
    table_header_ellipsis, table_text_height,
};
pub use table_filter::{
    TableFilter, TableFilterAction, TableFilterNode, TableFilterOption, TableFilterPanel,
};
pub use table_selection::{TableSelection, TableSelectionMode};
pub use transfer::{
    Transfer, TransferActionRenderer, TransferAppearance, TransferChange, TransferEvents,
    TransferFooter, TransferItem, TransferListBody, TransferListRenderer, TransferPagination,
    TransferPresentation, TransferRendering, TransferRowRenderer, TransferScroll,
    TransferSelectAllLabel, TransferSelectionCounts, TransferSide, TransferState,
};
pub use upload::{
    Upload, UploadAction, UploadFile, UploadFilePresentation, UploadItemActions, UploadItemRender,
    UploadPicture, UploadPictureLayout, UploadPresentation, UploadStatus, UploadView,
    UploadViewOptions, UploadViewOutput,
};
pub use upload_options::{
    IncomingUpload, UploadAccept, UploadAcceptFilter, UploadOptions, UploadRejection,
    UploadRejectionReason, UploadSelection,
};

/// Convert a caller's stable record key into an egui ID salt. Example: key 14 stays stable across sorting.
fn row_id(key: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// Create a named action with the outlined Ant icon. Example: use "left" for the previous-page action.
fn icon_button<'a>(label: &'a str, icon: &str) -> Button<'a> {
    OfficialIcon::find(icon, IconStyle::Outlined)
        .map_or_else(|| Button::new(label), |icon| Button::icon_only(label, icon))
}

/// Paint text with the current Ant body token. Example: a muted note uses the secondary ink.
fn data_text(ui: &mut egui::Ui, value: impl AsRef<str>, muted: bool) -> egui::Response {
    typography(
        ui,
        if muted {
            TextKind::Secondary
        } else {
            TextKind::Body
        },
        value,
    )
}

/// Allocate and paint an accessible text run with a metrics-derived font.
/// Example: `paint_text(ui, "Required", error, metrics.font(Size::Middle))` -> labeled response.
fn paint_text(
    ui: &mut egui::Ui,
    value: impl AsRef<str>,
    color: egui::Color32,
    font: egui::FontId,
) -> egui::Response {
    crate::paint_text(ui, value, font, color)
}
