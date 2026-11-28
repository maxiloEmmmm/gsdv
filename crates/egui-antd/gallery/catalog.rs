/// A page in the Ant Design 6.7.2 gallery.
pub struct Component {
    /// Component directory and route segment.
    pub slug: &'static str,
    /// Official component name.
    pub title: &'static str,
    /// Official component category.
    pub group: &'static str,
}

/// Components documented with their own official pages.
pub const COMPONENTS: &[Component] = &[
    Component {
        slug: "button",
        title: "Button",
        group: "通用",
    },
    Component {
        slug: "float-button",
        title: "FloatButton",
        group: "通用",
    },
    Component {
        slug: "icon",
        title: "Icon",
        group: "通用",
    },
    Component {
        slug: "typography",
        title: "Typography",
        group: "通用",
    },
    Component {
        slug: "divider",
        title: "Divider",
        group: "布局",
    },
    Component {
        slug: "flex",
        title: "Flex",
        group: "布局",
    },
    Component {
        slug: "grid",
        title: "Grid",
        group: "布局",
    },
    Component {
        slug: "layout",
        title: "Layout",
        group: "布局",
    },
    Component {
        slug: "masonry",
        title: "Masonry",
        group: "布局",
    },
    Component {
        slug: "space",
        title: "Space",
        group: "布局",
    },
    Component {
        slug: "splitter",
        title: "Splitter",
        group: "布局",
    },
    Component {
        slug: "anchor",
        title: "Anchor",
        group: "导航",
    },
    Component {
        slug: "breadcrumb",
        title: "Breadcrumb",
        group: "导航",
    },
    Component {
        slug: "dropdown",
        title: "Dropdown",
        group: "导航",
    },
    Component {
        slug: "menu",
        title: "Menu",
        group: "导航",
    },
    Component {
        slug: "pagination",
        title: "Pagination",
        group: "导航",
    },
    Component {
        slug: "steps",
        title: "Steps",
        group: "导航",
    },
    Component {
        slug: "tabs",
        title: "Tabs",
        group: "导航",
    },
    Component {
        slug: "auto-complete",
        title: "AutoComplete",
        group: "数据录入",
    },
    Component {
        slug: "cascader",
        title: "Cascader",
        group: "数据录入",
    },
    Component {
        slug: "checkbox",
        title: "Checkbox",
        group: "数据录入",
    },
    Component {
        slug: "color-picker",
        title: "ColorPicker",
        group: "数据录入",
    },
    Component {
        slug: "date-picker",
        title: "DatePicker",
        group: "数据录入",
    },
    Component {
        slug: "form",
        title: "Form",
        group: "数据录入",
    },
    Component {
        slug: "input",
        title: "Input",
        group: "数据录入",
    },
    Component {
        slug: "input-number",
        title: "InputNumber",
        group: "数据录入",
    },
    Component {
        slug: "mentions",
        title: "Mentions",
        group: "数据录入",
    },
    Component {
        slug: "radio",
        title: "Radio",
        group: "数据录入",
    },
    Component {
        slug: "rate",
        title: "Rate",
        group: "数据录入",
    },
    Component {
        slug: "select",
        title: "Select",
        group: "数据录入",
    },
    Component {
        slug: "slider",
        title: "Slider",
        group: "数据录入",
    },
    Component {
        slug: "switch",
        title: "Switch",
        group: "数据录入",
    },
    Component {
        slug: "time-picker",
        title: "TimePicker",
        group: "数据录入",
    },
    Component {
        slug: "transfer",
        title: "Transfer",
        group: "数据录入",
    },
    Component {
        slug: "tree-select",
        title: "TreeSelect",
        group: "数据录入",
    },
    Component {
        slug: "upload",
        title: "Upload",
        group: "数据录入",
    },
    Component {
        slug: "avatar",
        title: "Avatar",
        group: "数据展示",
    },
    Component {
        slug: "badge",
        title: "Badge",
        group: "数据展示",
    },
    Component {
        slug: "calendar",
        title: "Calendar",
        group: "数据展示",
    },
    Component {
        slug: "card",
        title: "Card",
        group: "数据展示",
    },
    Component {
        slug: "carousel",
        title: "Carousel",
        group: "数据展示",
    },
    Component {
        slug: "collapse",
        title: "Collapse",
        group: "数据展示",
    },
    Component {
        slug: "descriptions",
        title: "Descriptions",
        group: "数据展示",
    },
    Component {
        slug: "empty",
        title: "Empty",
        group: "数据展示",
    },
    Component {
        slug: "image",
        title: "Image",
        group: "数据展示",
    },
    Component {
        slug: "list",
        title: "List",
        group: "数据展示",
    },
    Component {
        slug: "listy",
        title: "Listy",
        group: "数据展示",
    },
    Component {
        slug: "popover",
        title: "Popover",
        group: "数据展示",
    },
    Component {
        slug: "qr-code",
        title: "QRCode",
        group: "数据展示",
    },
    Component {
        slug: "segmented",
        title: "Segmented",
        group: "数据展示",
    },
    Component {
        slug: "statistic",
        title: "Statistic",
        group: "数据展示",
    },
    Component {
        slug: "table",
        title: "Table",
        group: "数据展示",
    },
    Component {
        slug: "tag",
        title: "Tag",
        group: "数据展示",
    },
    Component {
        slug: "timeline",
        title: "Timeline",
        group: "数据展示",
    },
    Component {
        slug: "tooltip",
        title: "Tooltip",
        group: "数据展示",
    },
    Component {
        slug: "tour",
        title: "Tour",
        group: "数据展示",
    },
    Component {
        slug: "tree",
        title: "Tree",
        group: "数据展示",
    },
    Component {
        slug: "alert",
        title: "Alert",
        group: "反馈",
    },
    Component {
        slug: "drawer",
        title: "Drawer",
        group: "反馈",
    },
    Component {
        slug: "message",
        title: "Message",
        group: "反馈",
    },
    Component {
        slug: "modal",
        title: "Modal",
        group: "反馈",
    },
    Component {
        slug: "notification",
        title: "Notification",
        group: "反馈",
    },
    Component {
        slug: "popconfirm",
        title: "Popconfirm",
        group: "反馈",
    },
    Component {
        slug: "progress",
        title: "Progress",
        group: "反馈",
    },
    Component {
        slug: "result",
        title: "Result",
        group: "反馈",
    },
    Component {
        slug: "skeleton",
        title: "Skeleton",
        group: "反馈",
    },
    Component {
        slug: "spin",
        title: "Spin",
        group: "反馈",
    },
    Component {
        slug: "watermark",
        title: "Watermark",
        group: "反馈",
    },
    Component {
        slug: "affix",
        title: "Affix",
        group: "其他",
    },
    Component {
        slug: "app",
        title: "App",
        group: "其他",
    },
    Component {
        slug: "border-beam",
        title: "BorderBeam",
        group: "其他",
    },
    Component {
        slug: "config-provider",
        title: "ConfigProvider",
        group: "其他",
    },
];

/// Resolve a page by stable URL name. Example: `component("button")` resolves Button.
pub fn component(slug: &str) -> Option<&'static Component> {
    COMPONENTS.iter().find(|component| component.slug == slug)
}
