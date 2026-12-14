# API 收敛迁移表

每个组件保留一个最简入口和一个完整入口（`_with`，挂到已有控件上的用 `_on`）。删掉的中间入口只是补默认值，迁移时把默认值显式传入即可，渲染结果不变。

## Table

| 旧入口 | 新写法 |
|---|---|
| `show_with_selection(ui, s, &sel)` | `show_with(ui, s, TableOptions { selection: sel, ..Default::default() })` |
| `show_with_presentation(ui, s, &sel, p)` | `show_with(ui, s, TableOptions { selection: sel, body: TableBody::Paged(p) }).row_move` |
| `show_with_summary / _headers / _column_display / _bulk_selection` | `TableBody::Paged(TablePresentation { summary, headers, column_display, selection_actions, .. })` |
| `show_expandable(ui, s, &sel, expanded, exp)` / `_with_behavior` | `TableBody::Expandable { expanded, expansion, behavior }`，返回值读 `.expansion_changed` |
| `show_tree` / `show_tree_linked_selection` | `TableBody::Tree(TableTree { linked, .. })` |
| `show_with_viewport`、`show_with_viewport_selection`、`show_viewport_with_summary`、`show_expandable_with_viewport`、`show_indexed_expandable_with_viewport`、`show_expandable_viewport_with_behavior`、`show_viewport_features` | `TableBody::Virtual { viewport, features: TableViewportFeatures { summary, expansion, expansion_behavior, index, .. }, tree: None }`，返回值读 `.viewport` |
| `show_tree_with_viewport(.., tree, linked)` / `_features` | `TableBody::Virtual { viewport, features, tree: Some(TableTree { linked, .. }) }` |

`TableSelection` 现在是 `Copy`。分页表格与虚拟表格仍是两套渲染器，`TableBody` 的每个变体只带自己支持的字段。

## Select

| 旧入口 | 新写法 |
|---|---|
| `select_with(.., value, opts)` | `select_with(.., SelectMode::Single(value), opts)` |
| `select_configured(.., value, opts, pres)` | `select_with(.., SelectMode::Single(value), SelectOptions { presentation: pres, ..opts })` |
| `select_inline(..)` | 同上，再加 `show_label: false` |
| `select_multiple / _configured / _inline` | `SelectMode::Multiple(selected)` |
| `select_tags / select_tags_configured(.., suggestions, tags, ..)` | `select_with(.., suggestions, SelectMode::Tags(tags), ..)` |
| `select_remote(ui, id, label, remote, selected, opts)` | `select_with(ui, id, label, &[], SelectMode::Remote { remote, selected }, opts)` |
| `PaginationSizeChanger { presentation, .. }` | `PaginationSizeChanger { select: SelectOptions { presentation, show_search: true, .. }, .. }` |

## Upload

| 旧入口 | 新写法 |
|---|---|
| `show_button(ui, label)` | `show_with(ui, UploadView::Button { label }, UploadViewOptions::default()).action` |
| `show_button_with_download` + `presentation(..)` + `take_pasted_image` | `show_with(ui, view, UploadViewOptions { presentation, downloadable: true, .. })`，读 `.action` / `.download` / `.pasted_image` |
| `show_pictures(ui, label, layout, image)` | `show_with(ui, UploadView::Pictures { label, layout, image: &image }, ..).action` |
| `show_view(ui, view, opts)` | `show_with(ui, view, opts)` |
| `show_view_with_accept` | `UploadViewOptions { accept: Some(accept), .. }` |
| `show_view_with_extra` / `_with_file_presentation` / `_with_accept_and_file_presentation` | `UploadViewOptions { file_presentation: Some(&\|file\| UploadFilePresentation { extra, .. }), .. }` |

## 其他组件

| 删除的入口 | 合并到 | 新增参数（旧调用传默认值） |
|---|---|---|
| `tooltip_with(r, t, fill, popup)`、`tooltip_with_behavior` | `tooltip_with(r, t, fill, popup, behavior, open)` | `PopupBehavior::default(), None` |
| `popover_on(ui, a, popup, c)`、`popover_with_behavior` | `popover_on(ui, a, popup, behavior, open, c)` | 同上 |
| `modal_with_footer(.., content, footer)` | `modal_with(.., content, footer)` | `None` / `Some(&mut footer)` |
| `drawer_with(.., placement, opts, c)`、`drawer_presented` | `drawer_with(.., placement, opts, presentation, c)` | `DrawerPresentation::default()` |
| `tour_with(.., opts)`、`tour_presented` | `tour_with(.., opts, presentations)` | `&[]` |
| `dropdown_on(ui, t, items, opts)`、`dropdown_controlled`、`dropdown_with_popup` | `dropdown_on(ui, t, items, opts, open, selection, render) -> DropdownChanges` | `None, DropdownSelection::None, None`，旧返回值读 `.item` |
| `menu_presented`、`inline_menu_presented` | `menu_with`、`inline_menu_with` | `MenuPresentation::default()` |
| `tabs_with_extras`、`tabs_with_panel_state_and_extras` | `tabs_with`、`tabs_with_panel_state` | `TabBarExtras::default()` |
| `carousel_with_command` | `carousel_with(.., options, command, slide) -> (Response, CarouselChanges)` | `None`，旧返回值读 `.0` |
| `breadcrumb_with_render` | `breadcrumb_with(ui, trail, opts, render)` | `\|_\| None` |
| `steps_with_icon_render` | `steps_with(.., options, icon_render)` | `None` / `Some(&mut render)` |
| `tag_presented` | `tag_with(ui, label, opts, presentation)` | `TagPresentation::default()` |
| `descriptions_with_nodes` | `descriptions_with(.., opts, nodes)` | `&mut []` |
| `listy_grouped`、`listy_viewport` | `listy_with(ui, id, len, opts, viewport, row) -> Vec2` | `ListyViewport { groups, sticky, .. }`，旧返回值读 `.y` |
| `Feedback::notification_with_key`、`notification_presented` | `notification_with(ctx, key, status, title, detail, opts, presentation)` | `None` / `Some(key)`，`NotificationPresentation::default()` |
| `progress_with_presentation` | `progress_with(ui, f, opts, presentation)` | `ProgressPresentation::default()` |
| `image_presented`、`image_content_presented`、`image_preview_group_presented` | `image_with`、`image_content`、`image_preview_group_with` | `ImagePreviewPresentation::default()` |
| `QrCode::show_with_icon`、`show_with_status` | `QrCode::show_with(ui, size, opts, icon, status_render)` | `None, None` |
| `splitter_presented`、`splitter_panels_with_collapse`、`splitter_panels_presented` | `splitter_with`、`splitter_panels_with(.., collapse, presentation, ..)` | `SplitterPresentation::default()` |
| `layout_sider_configured`（旧 `layout_sider_with(.., trigger, ..)`） | `layout_sider_with(.., LayoutSiderBehavior { trigger, .. }, ..)` | 旧写法的 `reverse_arrow` 由 `options.end` 推导，`end: true` 时显式传 `reverse_arrow` |
| `ConfigProvider::show_with_metrics`、`show_with_tokens`、`show_configured` | `ConfigProvider::show_with(ui, metrics, tokens, defaults, c)` | `ComponentTokens::current(ui), ComponentDefaults::default()` |
| `date_picker_configured`、`time_picker_configured`、`calendar_configured` | `date_picker_with`、`time_picker_with`、`calendar_with` | `DatePickerBehavior` / `TimePickerBehavior` / `CalendarPresentation::default()` |
| `date_range_picker_with_order`、`date_range_picker_configured` | `date_range_picker_with(.., opts, DateRangeBehavior { order, .. })` | |
| `segmented_presented` | `segmented_with(.., opts, presentation)` | `SegmentedPresentation::default()` |
| `checkbox_mixed`、`checkbox_with_style` | `checkbox_with(ui, label, checked, mixed, style)` | `false` / `CheckboxStyle::default()` |
| `cascader_multiple`、`cascader_panel`、`cascader_panel_multiple` | `cascader_with(.., CascaderValue::Path/Checked(..), CascaderOptions { panel, .. })` | |
| `tree_select_multiple` | `tree_select_with(.., TreeSelectValue::One/Multiple(..), opts)` | |
| `form_field_with(.., validation: Option, opts, c)`、`form_field_with_messages` | `form_field_with(.., messages: &[..], opts, tooltip, c)` | `None` → `&[]`，`Some(m)` → `&[m]`，tooltip `None` |
| `form_input_item_with_messages`、`form_input_item_presented` | `form_input_item_with(.., messages, tooltip)` | `None` |
| `FormPathEditor::field_with(ui, f, c)` | `FormPathEditor::field(ui, f, c)` | |
| `field_with_layout`、`field_with_tooltip`、`field_without_item` | `FormPathEditor::field_with(ui, f, FormPathFieldOptions { layout, tooltip, item }, c)` | |
| `Transfer::show_change`、`show_presented`、`show_rendered`、`show_with_events`、`show_with_panes` | `Transfer::show_with(ui, s, presentation, rendering, custom_list, panes) -> TransferEvents` | 默认值，旧返回值读 `.movement` |

## 保留的多入口

- `foo` / `foo_on`：自建触发器与挂到已有 `Response` 是两种锚点（`popover`、`popconfirm`、`badge_on`、`date_picker_on`、`date_range_picker_on`、`border_beam_on`）。
- 返回契约不同：`card_with` 保证有主体（`InnerResponse<R>`），`card_presented` 可能跳过主体（`CardResult<R>`）；`alert_controlled`、`color_picker_controlled` 额外持有受控状态。
- 输入类型不同：`empty_with` 的描述是文本，`empty_presented` 是自绘；`input_number_with`（`f64`）与 `input_number_optional`（`Option<f64>`）、`input_number_field` 走不同字段外观；`listy_viewport_with_row_heights` 用可变行高。
- `dropdown_with_popup_state`、`tabs_with_panel_state` 携带泛型面板状态。

## 表单状态的取舍

三种状态类型保留，因为各自有对方表达不了的能力：

- `FormState<Values>`：调用方自己的强类型模型，字段用 `fn(&mut Values) -> &mut String` 投影，规则在编译期拿到整个类型。
- `AsyncFormState<Values>`：已经是 `FormState` 上的薄层（`pub form: FormState<Values>`），只增加异步规则的防抖、派发和过期丢弃。
- `FormPathState`：动态的 `FormValue` 树，支持 Form.List 下标路径、卸载保留、按路径的依赖。

把强类型表单并入 `FormPathState` 需要把调用方模型序列化成 `FormValue`，会丢掉编译期类型检查，所以没有合并。真正重复的是问题的严重度排序，现已统一到 `FormIssue::severity`，`FormPathState` 与 `AsyncFormState` 共用。

`FormState::validate_field` 的选取规则与另外两者不同：它取第一个 Error，否则取第一个非 Error 的问题，所以规则依次返回 Normal、Warning 时显示 Normal，而另外两者显示 Warning。本次保持原行为，没有改。
