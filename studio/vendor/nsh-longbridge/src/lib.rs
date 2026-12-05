//! nsh-longbridge: Longbridge's shared NSH component library. A quiet,
//! neutral look (the `neutral` palette by default) on `nsh/base`'s
//! behavior, one Rust implementation for TSX apps (`import { Button } from
//! "nsh-longbridge"`) and Rust apps (`use nsh_longbridge::button`).
//!
//! - [`theme`]: tokens in three layers (seeds, semantic, per component),
//!   how a read resolves (a scope, the app's tokens, the derived
//!   default), and the registry `themes/default.json` is made of.
//! - [`foundation`]: `Size`, control heights and hit slop, text sizes and
//!   line heights, focus ring, press feedback, motion, shadows, icons, the
//!   field look, the library's own words.
//! - [`components`]: one file per component.
//!
//! Contracts: `docs/tokens.md`, `docs/conventions.md`,
//! `docs/components/<component>.md`.

pub mod components;
pub mod foundation;
pub mod theme;

use nsh_core::prelude::*;

/// `chrono`, the dates of `Calendar` and `DatePicker`: the version
/// `nsh/base` uses, so an app builds its dates with the same crate.
pub use chrono;

pub use crate::{
    components::{
        accordion::{
            Accordion, AccordionElement, AccordionEvent, AccordionItem, AccordionItemElement,
            AccordionItemProps, AccordionPanel, AccordionPanelElement, AccordionPanelProps,
            AccordionProps, AccordionTrigger, AccordionTriggerElement, AccordionTriggerProps,
            accordion, accordion_item, accordion_panel, accordion_trigger,
        },
        alert::{
            Alert, AlertAction, AlertActionElement, AlertActionProps, AlertDescription,
            AlertDescriptionElement, AlertDescriptionProps, AlertElement, AlertProps, AlertTitle,
            AlertTitleElement, AlertTitleProps, AlertVariant, alert, alert_action,
            alert_description, alert_title,
        },
        alert_dialog::{
            AlertDialog, AlertDialogAction, AlertDialogActionElement, AlertDialogCancel,
            AlertDialogCancelElement, AlertDialogContent, AlertDialogContentElement,
            AlertDialogContentProps, AlertDialogDescription, AlertDialogDescriptionElement,
            AlertDialogDescriptionProps, AlertDialogElement, AlertDialogEvent, AlertDialogFooter,
            AlertDialogFooterElement, AlertDialogFooterProps, AlertDialogHeader,
            AlertDialogHeaderElement, AlertDialogHeaderProps, AlertDialogMedia,
            AlertDialogMediaElement, AlertDialogMediaProps, AlertDialogProps, AlertDialogTitle,
            AlertDialogTitleElement, AlertDialogTitleProps, alert_dialog, alert_dialog_action,
            alert_dialog_cancel, alert_dialog_content, alert_dialog_description,
            alert_dialog_footer, alert_dialog_header, alert_dialog_media, alert_dialog_title,
        },
        avatar::{
            Avatar, AvatarBadge, AvatarBadgeElement, AvatarBadgeProps, AvatarElement, AvatarEvent,
            AvatarGroup, AvatarGroupCount, AvatarGroupCountElement, AvatarGroupElement,
            AvatarGroupProps, AvatarProps, AvatarStatus, avatar, avatar_badge, avatar_group,
            avatar_group_count,
        },
        badge::{Badge, BadgeElement, BadgeProps, BadgeVariant, badge},
        breadcrumb::{
            Breadcrumb, BreadcrumbElement, BreadcrumbEllipsis, BreadcrumbEllipsisElement,
            BreadcrumbEllipsisProps, BreadcrumbItem, BreadcrumbItemElement, BreadcrumbItemProps,
            BreadcrumbLink, BreadcrumbLinkElement, BreadcrumbLinkEvent, BreadcrumbLinkProps,
            BreadcrumbList, BreadcrumbListElement, BreadcrumbListProps, BreadcrumbPage,
            BreadcrumbPageElement, BreadcrumbPageProps, BreadcrumbProps, BreadcrumbSeparator,
            BreadcrumbSeparatorElement, BreadcrumbSeparatorProps, breadcrumb, breadcrumb_ellipsis,
            breadcrumb_item, breadcrumb_link, breadcrumb_list, breadcrumb_page,
            breadcrumb_separator,
        },
        button::{Button, ButtonElement, ButtonEvent, ButtonProps, ButtonVariant, button},
        button_group::{
            ButtonGroup, ButtonGroupElement, ButtonGroupProps, ButtonGroupSeparator,
            ButtonGroupSeparatorElement, ButtonGroupSeparatorProps, ButtonGroupText,
            ButtonGroupTextElement, ButtonGroupTextProps, button_group, button_group_separator,
            button_group_text,
        },
        calendar::{
            Calendar, CalendarElement, CalendarEntry, CalendarEvent, CalendarItemKind,
            CalendarProps, CalendarValue, Date, Matcher, YearRange, calendar,
        },
        card::{
            Card, CardAction, CardActionElement, CardActionProps, CardContent, CardContentElement,
            CardContentProps, CardDescription, CardDescriptionElement, CardDescriptionProps,
            CardElement, CardFooter, CardFooterElement, CardFooterProps, CardHeader,
            CardHeaderElement, CardHeaderProps, CardProps, CardTitle, CardTitleElement,
            CardTitleProps, card, card_action, card_content, card_description, card_footer,
            card_header, card_title,
        },
        checkbox::{
            Checkbox, CheckboxApi, CheckboxElement, CheckboxEvent, CheckboxProps, checkbox,
        },
        combobox::{Combobox, ComboboxElement, ComboboxEvent, ComboboxProps, combobox},
        command::{
            Command, CommandApi, CommandDialog, CommandDialogElement, CommandDialogProps,
            CommandElement, CommandEntry, CommandEvent, CommandItem, CommandProps, command,
            command_dialog,
        },
        context_menu::{
            ContextMenu, ContextMenuElement, ContextMenuEvents, ContextMenuProps, context_menu,
        },
        data_table::{
            DataTable, DataTableAlign, DataTableApi, DataTableCell, DataTableCellClass,
            DataTableCellPosition, DataTableCellRange, DataTableClasses, DataTableColumn,
            DataTableColumnGroup, DataTableColumnMove, DataTableColumnPress, DataTableContextMenu,
            DataTableDump, DataTableElement, DataTableEvent, DataTableHeaderCell, DataTablePress,
            DataTableProps, DataTableRange, DataTableRows, DataTableSelection, DataTableSort,
            DataTableSortDirection, DataTableStyles, DataTableTarget, data_table,
        },
        date_picker::{
            DatePicker, DatePickerApi, DatePickerElement, DatePickerEvent, DatePickerProps,
            DatePickerValue, DateRangePreset, DateTime, HourCycle, PickedDate, TimeOfDay,
            TimePrecision, date_picker,
        },
        dialog::{
            Dialog, DialogClose, DialogCloseElement, DialogCloseProps, DialogContent,
            DialogContentElement, DialogContentProps, DialogDescription, DialogDescriptionElement,
            DialogDescriptionProps, DialogElement, DialogEvent, DialogFooter, DialogFooterElement,
            DialogFooterProps, DialogHeader, DialogHeaderElement, DialogHeaderProps,
            DialogPlacement, DialogProps, DialogTitle, DialogTitleElement, DialogTitleProps,
            dialog, dialog_close, dialog_content, dialog_description, dialog_footer, dialog_header,
            dialog_title,
        },
        dropdown_menu::{
            DropdownMenu, DropdownMenuCheckboxItem, DropdownMenuCheckboxItemElement,
            DropdownMenuCheckboxItemEvent, DropdownMenuCheckboxItemProps, DropdownMenuElement,
            DropdownMenuEvent, DropdownMenuGroup, DropdownMenuGroupElement, DropdownMenuGroupProps,
            DropdownMenuItem, DropdownMenuItemElement, DropdownMenuItemEvent,
            DropdownMenuItemProps, DropdownMenuLabel, DropdownMenuLabelElement,
            DropdownMenuLabelProps, DropdownMenuProps, DropdownMenuRadioGroup,
            DropdownMenuRadioGroupElement, DropdownMenuRadioGroupEvent,
            DropdownMenuRadioGroupProps, DropdownMenuRadioItem, DropdownMenuRadioItemElement,
            DropdownMenuRadioItemProps, DropdownMenuSeparator, DropdownMenuSeparatorElement,
            DropdownMenuSeparatorProps, DropdownMenuShortcut, DropdownMenuShortcutElement,
            DropdownMenuShortcutProps, DropdownMenuSub, DropdownMenuSubElement,
            DropdownMenuSubEvent, DropdownMenuSubProps, DropdownMenuSubTrigger,
            DropdownMenuSubTriggerElement, DropdownMenuSubTriggerProps, MenuItemVariant,
            dropdown_menu, dropdown_menu_checkbox_item, dropdown_menu_group, dropdown_menu_item,
            dropdown_menu_label, dropdown_menu_radio_group, dropdown_menu_radio_item,
            dropdown_menu_separator, dropdown_menu_shortcut, dropdown_menu_sub,
            dropdown_menu_sub_trigger,
        },
        empty::{
            Empty, EmptyContent, EmptyContentElement, EmptyContentProps, EmptyDescription,
            EmptyDescriptionElement, EmptyDescriptionProps, EmptyElement, EmptyHeader,
            EmptyHeaderElement, EmptyHeaderProps, EmptyMedia, EmptyMediaElement, EmptyMediaProps,
            EmptyMediaVariant, EmptyProps, EmptyTitle, EmptyTitleElement, EmptyTitleProps, empty,
            empty_content, empty_description, empty_header, empty_media, empty_title,
        },
        field::{
            Field, FieldContent, FieldContentElement, FieldContentProps, FieldDescription,
            FieldDescriptionElement, FieldDescriptionProps, FieldElement, FieldError,
            FieldErrorElement, FieldErrorMessage, FieldErrorProps, FieldErrors, FieldGroup,
            FieldGroupElement, FieldGroupProps, FieldLabel, FieldLabelElement, FieldLabelProps,
            FieldLegend, FieldLegendElement, FieldLegendProps, FieldLegendVariant,
            FieldOrientation, FieldProps, FieldSeparator, FieldSeparatorElement,
            FieldSeparatorProps, FieldSet, FieldSetElement, FieldSetProps, FieldTitle,
            FieldTitleElement, FieldTitleProps, field, field_content, field_description,
            field_error, field_group, field_label, field_legend, field_separator, field_set,
            field_title,
        },
        hover_card::{HoverCard, HoverCardElement, HoverCardEvent, HoverCardProps, hover_card},
        input::{
            AutoComplete, Input, InputApi, InputCaretEvent, InputElement, InputEvent,
            InputPasteEvent, InputPastedFile, InputProps, InputUnreadFile, InputVariant, input,
        },
        input_group::{
            InputGroup, InputGroupAddon, InputGroupAddonElement, InputGroupAddonProps,
            InputGroupAlign, InputGroupButton, InputGroupButtonElement, InputGroupButtonEvent,
            InputGroupButtonProps, InputGroupElement, InputGroupPasswordToggle,
            InputGroupPasswordToggleElement, InputGroupPasswordToggleEvent,
            InputGroupPasswordToggleProps, InputGroupProps, input_group, input_group_addon,
            input_group_button, input_group_password_toggle,
        },
        kbd::{
            Kbd, KbdElement, KbdGroup, KbdGroupElement, KbdGroupProps, KbdProps, kbd, kbd_group,
        },
        label::{Label, LabelElement, LabelProps, label},
        number_input::{
            NumberInput, NumberInputApi, NumberInputElement, NumberInputEvent, NumberInputProps,
            number_input,
        },
        pagination::{
            Pagination, PaginationElement, PaginationEvent, PaginationItemKind,
            PaginationItemState, PaginationProps, pagination, pagination_items,
        },
        popover::{
            Popover, PopoverDescription, PopoverDescriptionElement, PopoverDescriptionProps,
            PopoverElement, PopoverEvent, PopoverHeader, PopoverHeaderElement, PopoverHeaderProps,
            PopoverProps, PopoverTitle, PopoverTitleElement, PopoverTitleProps, popover,
            popover_description, popover_header, popover_title,
        },
        progress::{Progress, ProgressElement, ProgressProps, progress},
        radio_group::{
            RadioGroup, RadioGroupElement, RadioGroupEvent, RadioGroupItem, RadioGroupItemElement,
            RadioGroupItemProps, RadioGroupProps, radio_group, radio_group_item,
        },
        resizable::{
            ResizablePanel, ResizablePanelElement, ResizablePanelEvent, ResizablePanelGroup,
            ResizablePanelGroupElement, ResizablePanelGroupEvent, ResizablePanelGroupProps,
            ResizablePanelProps, resizable_panel, resizable_panel_group,
        },
        scroll_area::{
            ScrollArea, ScrollAreaElement, ScrollAreaOrientation, ScrollAreaProps, ScrollbarMode,
            scroll_area,
        },
        select::{
            Select, SelectApi, SelectElement, SelectEntry, SelectEvent, SelectItem, SelectProps,
            SelectValue, select,
        },
        selection_bar::{
            SelectionBar, SelectionBarAction, SelectionBarActionElement, SelectionBarActionEvent,
            SelectionBarActionProps, SelectionBarActionVariant, SelectionBarElement,
            SelectionBarEvent, SelectionBarPlacement, SelectionBarProps, SelectionBarSeparator,
            SelectionBarSeparatorElement, SelectionBarSeparatorProps, selection_bar,
            selection_bar_action, selection_bar_separator,
        },
        separator::{Separator, SeparatorElement, SeparatorProps, separator},
        sheet::{
            Sheet, SheetClose, SheetCloseElement, SheetContent, SheetContentElement,
            SheetContentProps, SheetDescription, SheetDescriptionElement, SheetDescriptionProps,
            SheetElement, SheetEvent, SheetFooter, SheetFooterElement, SheetFooterProps,
            SheetHeader, SheetHeaderElement, SheetHeaderProps, SheetProps, SheetTitle,
            SheetTitleElement, SheetTitleProps, sheet, sheet_close, sheet_content,
            sheet_description, sheet_footer, sheet_header, sheet_title,
        },
        shimmer::{Shimmer, ShimmerElement, ShimmerProps, shimmer},
        skeleton::{Skeleton, SkeletonElement, SkeletonProps, skeleton},
        slider::{
            Slider, SliderBubble, SliderElement, SliderEvent, SliderFormat, SliderMark,
            SliderProps, SliderScale, SliderValue, slider,
        },
        spinner::{Spinner, SpinnerElement, SpinnerProps, spinner},
        stepper::{
            Stepper, StepperElement, StepperEvent, StepperItem, StepperItemElement,
            StepperItemProps, StepperProps, stepper, stepper_item,
        },
        switch::{Switch, SwitchApi, SwitchElement, SwitchEvent, SwitchProps, switch},
        table::{
            Table, TableBody, TableBodyElement, TableBodyProps, TableCaption, TableCaptionElement,
            TableCaptionProps, TableCell, TableCellElement, TableCellProps, TableElement,
            TableFooter, TableFooterElement, TableHead, TableHeadElement, TableHeader,
            TableHeaderElement, TableHeaderProps, TableProps, TableRow, TableRowElement,
            TableRowProps, table, table_body, table_caption, table_cell, table_footer, table_head,
            table_header, table_row,
        },
        tabs::{
            Tabs, TabsClose, TabsCloseElement, TabsCloseProps, TabsContent, TabsContentElement,
            TabsContentProps, TabsElement, TabsEvent, TabsList, TabsListElement, TabsListProps,
            TabsProps, TabsTrigger, TabsTriggerElement, TabsTriggerEvent, TabsTriggerProps,
            TabsVariant, tabs, tabs_close, tabs_content, tabs_list, tabs_trigger,
        },
        textarea::{
            Textarea, TextareaApi, TextareaElement, TextareaEvent, TextareaProps, textarea,
        },
        time_field::{TimeField, TimeFieldElement, TimeFieldEvent, TimeFieldProps, time_field},
        toast::{
            ToastAnswer, ToastAnswerFuture, ToastAutoClose, ToastBuilder, ToastButton,
            ToastDismiss, ToastIcon, ToastKind, ToastOffset, ToastOptions, ToastPlacement,
            ToastResult, Toaster, ToasterElement, ToasterEvent, ToasterOutlet,
            ToasterOutletElement, ToasterOutletProps, ToasterProps, dismiss_toast, toast, toaster,
            toaster_outlet,
        },
        toggle::{Toggle, ToggleElement, ToggleEvent, ToggleProps, ToggleVariant, toggle},
        toggle_group::{
            ToggleGroup, ToggleGroupElement, ToggleGroupEvent, ToggleGroupItem,
            ToggleGroupItemElement, ToggleGroupItemProps, ToggleGroupProps, toggle_group,
            toggle_group_item,
        },
        tooltip::{Tooltip, TooltipElement, TooltipEvent, TooltipProps, tooltip},
        tree::{Tree, TreeApi, TreeElement, TreeEntry, TreeEvent, TreeItem, TreeProps, tree},
    },
    foundation::{
        FieldRef, Icon, IconElement, IconName, IconProps, PointerType, PressEvent, Size, icon,
        labels::{self, set_translator},
    },
    theme::{
        ScopeTokens, Theme, ThemeAppearance, ThemeScope, ThemeScopeElement, ThemeScopeProps,
        provide_theme_scope, provide_theme_scope_with, theme, theme_scope,
    },
};

/// The library's UI set: what TSX imports from `nsh-longbridge`.
#[native_module("nsh-longbridge")]
fn native(registry: &mut Registry) {
    registry
        .register::<Accordion>()
        .register::<AccordionItem>()
        .register::<AccordionPanel>()
        .register::<AccordionTrigger>()
        .register::<Alert>()
        .register::<AlertAction>()
        .register::<AlertDescription>()
        .register::<AlertTitle>()
        .register::<AlertDialog>()
        .register::<AlertDialogAction>()
        .register::<AlertDialogCancel>()
        .register::<AlertDialogContent>()
        .register::<AlertDialogDescription>()
        .register::<AlertDialogFooter>()
        .register::<AlertDialogHeader>()
        .register::<AlertDialogMedia>()
        .register::<AlertDialogTitle>()
        .register::<Avatar>()
        .register::<AvatarBadge>()
        .register::<AvatarGroup>()
        .register::<AvatarGroupCount>()
        .register::<Badge>()
        .register::<Breadcrumb>()
        .register::<BreadcrumbList>()
        .register::<BreadcrumbItem>()
        .register::<BreadcrumbLink>()
        .register::<BreadcrumbPage>()
        .register::<BreadcrumbSeparator>()
        .register::<BreadcrumbEllipsis>()
        .register::<Button>()
        .register::<ButtonGroup>()
        .register::<ButtonGroupSeparator>()
        .register::<ButtonGroupText>()
        .register::<Calendar>()
        .register::<Card>()
        .register::<CardAction>()
        .register::<CardContent>()
        .register::<CardDescription>()
        .register::<CardFooter>()
        .register::<CardHeader>()
        .register::<CardTitle>()
        .register::<Checkbox>()
        .register::<DataTable>()
        .register::<DatePicker>()
        .register::<Combobox>()
        .register::<Command>()
        .register::<CommandDialog>()
        .register::<ContextMenu>()
        .register::<Dialog>()
        .register::<DialogClose>()
        .register::<DialogContent>()
        .register::<DialogDescription>()
        .register::<DialogFooter>()
        .register::<DialogHeader>()
        .register::<DialogTitle>()
        .register::<DropdownMenu>()
        .register::<DropdownMenuCheckboxItem>()
        .register::<DropdownMenuGroup>()
        .register::<DropdownMenuItem>()
        .register::<DropdownMenuLabel>()
        .register::<DropdownMenuRadioGroup>()
        .register::<DropdownMenuRadioItem>()
        .register::<DropdownMenuSeparator>()
        .register::<DropdownMenuShortcut>()
        .register::<DropdownMenuSub>()
        .register::<DropdownMenuSubTrigger>()
        .register::<Empty>()
        .register::<EmptyContent>()
        .register::<EmptyDescription>()
        .register::<EmptyHeader>()
        .register::<EmptyMedia>()
        .register::<EmptyTitle>()
        .register::<Field>()
        .register::<FieldContent>()
        .register::<FieldDescription>()
        .register::<FieldError>()
        .register::<FieldGroup>()
        .register::<FieldLabel>()
        .register::<FieldLegend>()
        .register::<FieldSeparator>()
        .register::<FieldSet>()
        .register::<FieldTitle>()
        .register::<HoverCard>()
        .register::<Icon>()
        .register::<Input>()
        .register::<InputGroup>()
        .register::<InputGroupAddon>()
        .register::<InputGroupButton>()
        .register::<InputGroupPasswordToggle>()
        .register::<NumberInput>()
        .register::<Kbd>()
        .register::<KbdGroup>()
        .register::<Label>()
        .register::<Pagination>()
        .register::<Popover>()
        .register::<PopoverDescription>()
        .register::<PopoverHeader>()
        .register::<PopoverTitle>()
        .register::<Progress>()
        .register::<RadioGroup>()
        .register::<RadioGroupItem>()
        .register::<ResizablePanel>()
        .register::<ResizablePanelGroup>()
        .register::<ScrollArea>()
        .register::<Select>()
        .register::<SelectionBar>()
        .register::<SelectionBarAction>()
        .register::<SelectionBarSeparator>()
        .register::<Separator>()
        .register::<Sheet>()
        .register::<SheetClose>()
        .register::<SheetContent>()
        .register::<SheetDescription>()
        .register::<SheetFooter>()
        .register::<SheetHeader>()
        .register::<SheetTitle>()
        .register::<Shimmer>()
        .register::<Skeleton>()
        .register::<Slider>()
        .register::<Spinner>()
        .register::<Stepper>()
        .register::<StepperItem>()
        .register::<Switch>()
        .register::<Table>()
        .register::<TableBody>()
        .register::<TableCaption>()
        .register::<TableCell>()
        .register::<TableFooter>()
        .register::<TableHead>()
        .register::<TableHeader>()
        .register::<TableRow>()
        .register::<Tabs>()
        .register::<TabsClose>()
        .register::<TabsContent>()
        .register::<TabsList>()
        .register::<TabsTrigger>()
        .register::<Textarea>()
        .register::<TimeField>()
        .register::<ThemeScope>()
        .register::<Toggle>()
        .register::<ToggleGroup>()
        .register::<ToggleGroupItem>()
        .register::<Tooltip>()
        .register::<Tree>()
        .register::<Toaster>()
        .register::<ToasterOutlet>()
        .module::<foundation::labels::Labels>()
        .module::<components::toast::Toasts>();
}
