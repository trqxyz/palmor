// `compare-gtk counter|todo|table|anim`
#include <gtk/gtk.h>

static const char *CSS =
    "window { background: white; color: #222; }"
    ".top { background: #00c853; color: white; font-size: 18px; border-radius: 0; border: 0; min-height: 60px; padding: 0; }"
    ".value { font-size: 48px; }"
    ".done { color: #999; text-decoration: line-through; }"
    ".changed { background: #e8f5e9; }";

static GtkWidget *top_button(const char *text, GCallback clicked, gpointer data) {
    GtkWidget *button = gtk_button_new_with_label(text);
    gtk_widget_add_css_class(button, "top");
    g_signal_connect(button, "clicked", clicked, data);
    return button;
}

// ---- Counter
static void count(GtkButton *button, gpointer label) {
    static int n = 0;
    char text[16];
    g_snprintf(text, sizeof text, "%d", ++n);
    gtk_label_set_text(label, text);
}

static GtkWidget *counter(void) {
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0), *label = gtk_label_new("0");
    gtk_widget_add_css_class(label, "value");
    gtk_widget_set_vexpand(label, TRUE);
    gtk_box_append(GTK_BOX(box), top_button("+1", G_CALLBACK(count), label));
    gtk_box_append(GTK_BOX(box), label);
    return box;
}

// ---- Rows of the table and items of the list
#define TYPE_ITEM (item_get_type())
G_DECLARE_FINAL_TYPE(Item, item, COMPARE, ITEM, GObject)
struct _Item {
    GObject parent;
    char *text[4];
    gboolean on;  // changed, or done
};
enum { PROP_ON = 1, PROP_VALUE };
G_DEFINE_TYPE(Item, item, G_TYPE_OBJECT)

static void item_get(GObject *o, guint id, GValue *value, GParamSpec *spec) {
    Item *item = COMPARE_ITEM(o);
    if (id == PROP_ON) g_value_set_boolean(value, item->on);
    else g_value_set_string(value, item->text[2]);
}
static void item_set(GObject *o, guint id, const GValue *value, GParamSpec *spec) {
    Item *item = COMPARE_ITEM(o);
    if (id == PROP_ON) item->on = g_value_get_boolean(value);
    else g_set_str(&item->text[2], g_value_get_string(value));
}
static void item_finalize(GObject *o) {
    for (int i = 0; i < 4; i++) g_free(COMPARE_ITEM(o)->text[i]);
    G_OBJECT_CLASS(item_parent_class)->finalize(o);
}
static void item_class_init(ItemClass *class) {
    GObjectClass *object = G_OBJECT_CLASS(class);
    object->get_property = item_get;
    object->set_property = item_set;
    object->finalize = item_finalize;
    g_object_class_install_property(object, PROP_ON, g_param_spec_boolean("on", NULL, NULL, FALSE, G_PARAM_READWRITE));
    g_object_class_install_property(object, PROP_VALUE, g_param_spec_string("value", NULL, NULL, NULL, G_PARAM_READWRITE));
}
static void item_init(Item *item) {}

// ---- Table
static void set_changed(GObject *item, GParamSpec *spec, GtkWidget *label) {
    if (COMPARE_ITEM(item)->on) gtk_widget_add_css_class(label, "changed");
    else gtk_widget_remove_css_class(label, "changed");
}
static void cell_setup(GtkListItemFactory *factory, GtkListItem *cell, gpointer column) {
    GtkWidget *label = gtk_label_new(NULL);
    gtk_label_set_xalign(GTK_LABEL(label), 0);
    gtk_list_item_set_child(cell, label);
}
static void cell_bind(GtkListItemFactory *factory, GtkListItem *cell, gpointer column) {
    Item *item = gtk_list_item_get_item(cell);
    GtkWidget *label = gtk_list_item_get_child(cell);
    if (GPOINTER_TO_INT(column) == 2)
        g_object_set_data(G_OBJECT(cell), "binding", g_object_bind_property(item, "value", label, "label", G_BINDING_SYNC_CREATE));
    else
        gtk_label_set_text(GTK_LABEL(label), item->text[GPOINTER_TO_INT(column)]);
    set_changed(G_OBJECT(item), NULL, label);
    g_signal_connect(item, "notify::on", G_CALLBACK(set_changed), label);
}
static void cell_unbind(GtkListItemFactory *factory, GtkListItem *cell, gpointer column) {
    GBinding *binding = g_object_steal_data(G_OBJECT(cell), "binding");
    if (binding) g_binding_unbind(binding);
    g_signal_handlers_disconnect_by_func(gtk_list_item_get_item(cell), set_changed, gtk_list_item_get_child(cell));
}
static char *number(int i, int n) {
    char text[G_ASCII_DTOSTR_BUF_SIZE];
    return g_strdup(g_ascii_formatd(text, sizeof text, "%g", (i * 37 + n) % 1000 / 10.0));
}
static void update(GtkButton *button, gpointer store) {
    static int n = 0;
    n++;
    for (int i = n % 10; i < 10000; i += 10) {
        Item *item = g_list_model_get_item(store, i);
        g_autofree char *value = number(i, n);
        g_object_set(item, "value", value, "on", !item->on, NULL);
        g_object_unref(item);
    }
}
static GtkWidget *table(void) {
    GListStore *store = g_list_store_new(TYPE_ITEM);
    for (int i = 0; i < 10000; i++) {
        Item *item = g_object_new(TYPE_ITEM, NULL);
        item->text[0] = g_strdup_printf("%d", i);
        item->text[1] = g_strdup_printf("Item %d", i);
        item->text[2] = number(i, 0);
        item->text[3] = g_strdup(i % 3 ? "ready" : "waiting");
        g_list_store_append(store, item);
        g_object_unref(item);
    }
    GtkWidget *view = gtk_column_view_new(GTK_SELECTION_MODEL(gtk_no_selection_new(G_LIST_MODEL(store))));
    const char *titles[] = {"Number", "Name", "Value", "State"};
    for (int i = 0; i < 4; i++) {
        GtkListItemFactory *factory = gtk_signal_list_item_factory_new();
        g_signal_connect(factory, "setup", G_CALLBACK(cell_setup), GINT_TO_POINTER(i));
        g_signal_connect(factory, "bind", G_CALLBACK(cell_bind), GINT_TO_POINTER(i));
        g_signal_connect(factory, "unbind", G_CALLBACK(cell_unbind), GINT_TO_POINTER(i));
        GtkColumnViewColumn *column = gtk_column_view_column_new(titles[i], factory);
        gtk_column_view_column_set_expand(column, TRUE);
        gtk_column_view_append_column(GTK_COLUMN_VIEW(view), column);
        g_object_unref(column);
    }
    GtkWidget *scroll = gtk_scrolled_window_new(), *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0);
    gtk_widget_set_vexpand(scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), view);
    gtk_box_append(GTK_BOX(box), top_button("Update every 10th row", G_CALLBACK(update), store));
    gtk_box_append(GTK_BOX(box), scroll);
    return box;
}

// ---- Todos
static GListStore *todos;
static GtkFilter *filter;
static GtkWidget *left;
static int shown = 0;  // all, active, completed

static void todos_changed(void) {
    int n = 0;
    for (guint i = 0; i < g_list_model_get_n_items(G_LIST_MODEL(todos)); i++) {
        Item *item = g_list_model_get_item(G_LIST_MODEL(todos), i);
        n += !item->on;
        g_object_unref(item);
    }
    g_autofree char *text = g_strdup_printf("%d items left", n);
    gtk_label_set_text(GTK_LABEL(left), text);
    if (shown) gtk_filter_changed(filter, GTK_FILTER_CHANGE_DIFFERENT);
}
static gboolean is_shown(gpointer item, gpointer data) { return !shown || COMPARE_ITEM(item)->on == (shown == 2); }
static void add_todo(const char *title) {
    Item *item = g_object_new(TYPE_ITEM, NULL);
    item->text[0] = g_strdup(title);
    g_list_store_append(todos, item);
    g_object_unref(item);
}
static void toggle_all(GtkButton *button, gpointer data) {
    guint n = g_list_model_get_n_items(G_LIST_MODEL(todos));
    gboolean done = FALSE;
    for (guint i = 0; i < n; i++) {
        g_autoptr(GObject) item = g_list_model_get_item(G_LIST_MODEL(todos), i);
        done |= !COMPARE_ITEM(item)->on;
    }
    for (guint i = 0; i < n; i++) {
        g_autoptr(GObject) item = g_list_model_get_item(G_LIST_MODEL(todos), i);
        g_object_set(item, "on", done, NULL);
    }
    todos_changed();
}
static void entered(GtkEntry *entry, gpointer data) {
    g_autofree char *title = g_strstrip(g_strdup(gtk_editable_get_text(GTK_EDITABLE(entry))));
    if (!*title) return;
    add_todo(title);
    gtk_editable_set_text(GTK_EDITABLE(entry), "");
    todos_changed();
}
static void done_changed(GObject *item, GParamSpec *spec, GtkWidget *label) {
    if (COMPARE_ITEM(item)->on) gtk_widget_add_css_class(label, "done");
    else gtk_widget_remove_css_class(label, "done");
}
static void remove_todo(GtkButton *button, gpointer item) {
    guint at;
    if (g_list_store_find(todos, item, &at)) g_list_store_remove(todos, at);
    todos_changed();
}
static void clear_completed(GtkButton *button, gpointer data) {
    for (int i = g_list_model_get_n_items(G_LIST_MODEL(todos)) - 1; i >= 0; i--) {
        g_autoptr(GObject) item = g_list_model_get_item(G_LIST_MODEL(todos), i);
        if (COMPARE_ITEM(item)->on) g_list_store_remove(todos, i);
    }
    todos_changed();
}
static void show_only(GtkButton *button, gpointer which) {
    shown = GPOINTER_TO_INT(which);
    gtk_filter_changed(filter, GTK_FILTER_CHANGE_DIFFERENT);
}
static GtkWidget *todo_row(gpointer object, gpointer data) {
    Item *item = object;
    GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12), *check = gtk_check_button_new();
    GtkWidget *label = gtk_label_new(item->text[0]), *remove = gtk_button_new_with_label("\u00d7");
    gtk_label_set_xalign(GTK_LABEL(label), 0);
    gtk_widget_set_hexpand(label, TRUE);
    gtk_button_set_has_frame(GTK_BUTTON(remove), FALSE);
    g_object_bind_property(item, "on", check, "active", G_BINDING_SYNC_CREATE | G_BINDING_BIDIRECTIONAL);
    done_changed(object, NULL, label);
    g_signal_connect_object(item, "notify::on", G_CALLBACK(done_changed), label, 0);
    g_signal_connect(check, "toggled", G_CALLBACK(todos_changed), NULL);
    g_signal_connect(remove, "clicked", G_CALLBACK(remove_todo), item);
    gtk_box_append(GTK_BOX(row), check);
    gtk_box_append(GTK_BOX(row), label);
    gtk_box_append(GTK_BOX(row), remove);
    return row;
}
static GtkWidget *todo(void) {
    todos = g_list_store_new(TYPE_ITEM);
    left = gtk_label_new(NULL);
    filter = GTK_FILTER(gtk_custom_filter_new(is_shown, NULL, NULL));
    for (int i = 0; i < 12; i++) {
        g_autofree char *title = g_strdup_printf("Task %d", i);
        add_todo(title);
    }
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 0), *entry = gtk_entry_new(), *list = gtk_list_box_new();
    gtk_entry_set_placeholder_text(GTK_ENTRY(entry), "What needs to be done?");
    g_signal_connect(entry, "activate", G_CALLBACK(entered), NULL);
    gtk_list_box_bind_model(GTK_LIST_BOX(list), G_LIST_MODEL(gtk_filter_list_model_new(G_LIST_MODEL(todos), filter)), todo_row, NULL, NULL);
    GtkWidget *scroll = gtk_scrolled_window_new(), *footer = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
    gtk_widget_set_vexpand(scroll, TRUE);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), list);
    gtk_label_set_xalign(GTK_LABEL(left), 0);
    gtk_widget_set_hexpand(left, TRUE);
    gtk_box_append(GTK_BOX(footer), left);
    const char *names[] = {"All", "Active", "Completed"};
    for (int i = 0; i < 3; i++) {
        GtkWidget *button = gtk_button_new_with_label(names[i]);
        g_signal_connect(button, "clicked", G_CALLBACK(show_only), GINT_TO_POINTER(i));
        gtk_box_append(GTK_BOX(footer), button);
    }
    GtkWidget *clear = gtk_button_new_with_label("Clear completed");
    g_signal_connect(clear, "clicked", G_CALLBACK(clear_completed), NULL);
    gtk_box_append(GTK_BOX(footer), clear);
    gtk_box_append(GTK_BOX(box), top_button("Toggle all", G_CALLBACK(toggle_all), NULL));
    gtk_box_append(GTK_BOX(box), entry);
    gtk_box_append(GTK_BOX(box), scroll);
    gtk_box_append(GTK_BOX(box), footer);
    todos_changed();
    return box;
}

// ---- Animation: a widget that draws the dots with GSK, on the GPU
G_DECLARE_FINAL_TYPE(Dots, dots, COMPARE, DOTS, GtkWidget)
struct _Dots { GtkWidget parent; };
G_DEFINE_TYPE(Dots, dots, GTK_TYPE_WIDGET)

static void dots_snapshot(GtkWidget *widget, GtkSnapshot *snapshot) {
    double time = gdk_frame_clock_get_frame_time(gtk_widget_get_frame_clock(widget)) / 1e6;
    for (int i = 0; i < 500; i++) {
        // 2 s there, 2 s back, with `ease-in-out`
        double phase = fmod(time + i * 0.037, 4.0) / 2.0, t = phase > 1 ? 2 - phase : phase;
        t = t * t * (3 - 2 * t);
        GdkRGBA color = {0, 0xc8 / 255.0, 0x53 / 255.0, 1 - 0.6 * t};
        graphene_rect_t bounds = GRAPHENE_RECT_INIT(i % 25 * 30 + 60 * t, i / 25 * 28 + 40 * t, 16, 16);
        GskRoundedRect dot;
        gsk_rounded_rect_init_from_rect(&dot, &bounds, 8);
        gtk_snapshot_push_rounded_clip(snapshot, &dot);
        gtk_snapshot_append_color(snapshot, &color, &bounds);
        gtk_snapshot_pop(snapshot);
    }
}
static void dots_class_init(DotsClass *class) { GTK_WIDGET_CLASS(class)->snapshot = dots_snapshot; }
static void dots_init(Dots *dots) {}
static gboolean tick(GtkWidget *widget, GdkFrameClock *clock, gpointer data) {
    gtk_widget_queue_draw(widget);
    return G_SOURCE_CONTINUE;
}
static GtkWidget *anim(void) {
    GtkWidget *widget = g_object_new(dots_get_type(), NULL);
    gtk_widget_add_tick_callback(widget, tick, NULL, NULL);
    return widget;
}

static void activate(GtkApplication *app, gpointer name) {
    // A light look whatever the system's theme is
    g_object_set(gtk_settings_get_default(), "gtk-interface-color-scheme", GTK_INTERFACE_COLOR_SCHEME_LIGHT,
                 "gtk-application-prefer-dark-theme", FALSE, "gtk-theme-name", "Default", NULL);
    GtkCssProvider *css = gtk_css_provider_new();
    gtk_css_provider_load_from_string(css, CSS);
    gtk_style_context_add_provider_for_display(gdk_display_get_default(), GTK_STYLE_PROVIDER(css), GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    GtkWidget *window = gtk_application_window_new(app);
    gtk_window_set_decorated(GTK_WINDOW(window), FALSE);
    gtk_window_set_default_size(GTK_WINDOW(window), 800, 600);
    gtk_window_set_child(GTK_WINDOW(window), g_str_equal(name, "todo") ? todo() : g_str_equal(name, "table") ? table() : g_str_equal(name, "anim") ? anim() : counter());
    gtk_window_present(GTK_WINDOW(window));
}

int main(int argc, char **argv) {
    GtkApplication *app = gtk_application_new("org.example.compare", G_APPLICATION_NON_UNIQUE);
    g_signal_connect(app, "activate", G_CALLBACK(activate), argc > 1 ? argv[1] : "counter");
    return g_application_run(G_APPLICATION(app), 1, argv);
}
