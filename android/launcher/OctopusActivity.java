package dev.octopus;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

public final class OctopusActivity extends Activity {
    static { System.loadLibrary("octopus_android"); }

    private static final int INK = 0xff1b1e21;
    private static final int MUTED = 0xff65696d;
    private static final int BACKGROUND = 0xffededed;
    private static final int PANEL = 0xfffdfdfd;
    private static final int SELECTED = 0xffeeeeef;
    private static final int SIDEBAR = 0xfff7f7f7;
    private static final int BORDER = 0xffe2e2e3;
    private final Handler handler = new Handler();
    private final Map<String, Field> fields = new LinkedHashMap<>();
    private final Map<String, EditText> editors = new LinkedHashMap<>();
    private long state;
    private boolean signedIn;
    private boolean refreshing;
    private String queuedAction;
    private boolean drawerOpen;
    private boolean taskOptions;
    private static final int TABLET_WIDTH_DP = 600;
    private static final int CONTENT_WIDTH_DP = 700;
    private String localeTag;
    private boolean tablet;
    private boolean tabletNavigationVisible = true;
    private LinearLayout tabletRail;
    private FrameLayout tabletTasks;
    private ScrollView contentScroll;
    private ScrollView taskScroll;
    private FrameLayout drawer;
    private View workspaceView;

    private interface Field { String value(); }

    private final Runnable polling = new Runnable() {
        @Override public void run() {
            submit("poll");
            handler.postDelayed(this, 3000);
        }
    };

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        getWindow().setStatusBarColor(BACKGROUND);
        getWindow().setNavigationBarColor(BACKGROUND);
        int appearance = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR;
        if (android.os.Build.VERSION.SDK_INT >= 26) appearance |= View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        else getWindow().setNavigationBarColor(INK);
        getWindow().getDecorView().setSystemUiVisibility(appearance);
        state = open();
        updateLanguage(false);
    }

    @Override public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        updateLanguage(true);
    }

    private String languageSetting() {
        return getPreferences(MODE_PRIVATE).getString("language", "system");
    }

    private void updateLanguage(boolean keepEditor) {
        String preference = languageSetting();
        localeTag = "system".equals(preference)
                ? getResources().getConfiguration().getLocales().get(0).toLanguageTag()
                : preference;
        display(localize(state, localeTag), keepEditor);
    }

    private void chooseLanguage() {
        String[] choices = {"system", "en", "zh-CN"};
        int selected = java.util.Arrays.asList(choices).indexOf(languageSetting());
        new AlertDialog.Builder(this)
                .setTitle(tr("Language"))
                .setSingleChoiceItems(new String[]{tr("System language"), "English", "简体中文"}, selected,
                        (dialog, index) -> {
                            getPreferences(MODE_PRIVATE).edit().putString("language", choices[index]).apply();
                            dialog.dismiss();
                            updateLanguage(true);
                        })
                .setNegativeButton(tr("Cancel"), null)
                .show();
    }

    private String tr(String label) {
        return translate(localeTag, label);
    }

    @Override public void onResume() {
        super.onResume();
        handler.postDelayed(polling, 3000);
    }

    @Override public void onPause() {
        handler.removeCallbacks(polling);
        super.onPause();
    }

    @Override public void onDestroy() {
        close(state);
        state = 0;
        super.onDestroy();
    }

    @Override public void onBackPressed() {
        if (drawerOpen) setDrawerOpen(false);
        else if (signedIn) submit("back");
        else super.onBackPressed();
    }

    private void submit(String name) {
        if (state == 0) return;
        boolean poll = name.equals("poll");
        if (!poll && !name.startsWith("task_project:")) {
            setDrawerOpen(false);
            if (!name.equals("save_task")) taskOptions = false;
        }
        if (refreshing) {
            if (!poll) queuedAction = name;
            return;
        }
        try {
            JSONObject input = new JSONObject();
            for (Map.Entry<String, Field> field : fields.entrySet()) {
                input.put(field.getKey(), field.getValue().value());
            }
            String output = event(state, name, input.toString());
            if (output == null) return;
            JSONObject change = new JSONObject(output);
            JSONObject screen = change.optJSONObject("frame");
            if (screen != null) display(screen.toString(), false);
            if (change.getBoolean("fetch")) {
                long current = state;
                refreshing = poll;
                new Thread(() -> {
                    boolean changed = fetch(current);
                    handler.post(() -> {
                        if (state != current) return;
                        refreshing = false;
                        if (changed) display(frame(current), poll);
                        if (queuedAction != null) {
                            String action = queuedAction;
                            queuedAction = null;
                            submit(action);
                        }
                    });
                }, "Octopus connection").start();
            }
        } catch (JSONException error) {
            throw new IllegalStateException(error);
        }
    }

    private void display(String json, boolean keepEditor) {
        if (json == null) return;
        String focused = null;
        int cursor = 0;
        int contentOffset = keepEditor && contentScroll != null ? contentScroll.getScrollY() : 0;
        int taskOffset = keepEditor && taskScroll != null ? taskScroll.getScrollY() : 0;
        boolean followTail = !keepEditor || contentScroll == null
                || contentScroll.getChildAt(0).getHeight() - contentOffset - contentScroll.getHeight() <= dp(48);
        Map<String, String> draft = new LinkedHashMap<>();
        if (keepEditor) {
            for (Map.Entry<String, Field> field : fields.entrySet()) {
                draft.put(field.getKey(), field.getValue().value());
            }
            View focus = getCurrentFocus();
            for (Map.Entry<String, EditText> entry : editors.entrySet()) {
                if (entry.getValue() == focus) {
                    focused = entry.getKey();
                    cursor = entry.getValue().getSelectionStart();
                    break;
                }
            }
        }
        try {
            JSONObject screen = new JSONObject(json);
            JSONArray controls = screen.getJSONArray("body");
            JSONArray composer = screen.optJSONArray("composer");
            restoreDraft(controls, draft);
            if (composer != null) restoreDraft(composer, draft);
            fields.clear();
            editors.clear();
            LinearLayout root = column();
            root.setFocusableInTouchMode(true);
            root.setBackgroundColor(BACKGROUND);

            LinearLayout toolbar = new LinearLayout(this);
            toolbar.setGravity(Gravity.CENTER_VERTICAL);
            toolbar.setPadding(dp(4), 0, dp(4), 0);
            signedIn = screen.getBoolean("navigation");
            String destination = screen.getString("destination");
            if (signedIn) {
                toolbar.addView(iconButton("Navigation", drawerOpen, this::toggleDrawer),
                        new LinearLayout.LayoutParams(dp(44), dp(44)));
            } else {
                toolbar.addView(new View(this), new LinearLayout.LayoutParams(dp(44), dp(44)));
            }
            JSONObject action = screen.optJSONObject("action");
            if (action != null) toolbar.addView(new View(this), new LinearLayout.LayoutParams(dp(44), dp(44)));
            String title = screen.getBoolean("task_canvas") ? tr("Tasks") : screen.getString("heading");
            TextView heading = text(title, 15, INK);
            heading.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
            heading.setGravity(Gravity.CENTER);
            heading.setPadding(dp(4), 0, dp(4), 0);
            heading.setMaxLines(1);
            heading.setEllipsize(android.text.TextUtils.TruncateAt.END);
            toolbar.addView(heading, new LinearLayout.LayoutParams(0, -2, 1));
            if (action != null) toolbar.addView(control(action), new LinearLayout.LayoutParams(dp(44), dp(44)));
            toolbar.addView(iconButton("Language", false, this::chooseLanguage),
                    new LinearLayout.LayoutParams(dp(44), dp(44)));
            root.addView(toolbar, new LinearLayout.LayoutParams(-1, dp(48)));

            FrameLayout shell = new FrameLayout(this);
            root.addView(shell, new LinearLayout.LayoutParams(-1, 0, 1));
            LinearLayout workspace = new LinearLayout(this);
            workspaceView = workspace;
            shell.addView(workspace, new FrameLayout.LayoutParams(-1, -1));
            tabletRail = navigation(destination, false);
            tabletTasks = new FrameLayout(this);
            tabletTasks.setBackgroundColor(SIDEBAR);
            tabletRail.setVisibility(View.GONE);
            tabletTasks.setVisibility(View.GONE);
            if (signedIn) {
                workspace.addView(tabletRail, new LinearLayout.LayoutParams(dp(48), -1));
                workspace.addView(tabletTasks, new LinearLayout.LayoutParams(dp(210), -1));
            }

            LinearLayout panel = column();
            panel.setBackgroundColor(PANEL);
            workspace.addView(panel, new LinearLayout.LayoutParams(0, -1, 1));

            String error = screen.getString("error");
            if (!error.isEmpty()) {
                TextView detail = text(error, 14, 0xff9a2330);
                detail.setPadding(dp(16), dp(8), dp(16), dp(8));
                panel.addView(detail);
            }

            ScrollView scrolling = new ScrollView(this);
            contentScroll = scrolling;
            scrolling.setFillViewport(true);
            scrolling.setVerticalScrollBarEnabled(false);
            LinearLayout body = column();
            body.setPadding(dp(16), dp(16), dp(16), dp(16));
            boolean welcome = screen.getBoolean("welcome_mark");
            if (welcome) {
                if (signedIn) body.setGravity(Gravity.CENTER_VERTICAL);
                addMark(body);
            } else if ("Home".equals(destination) && composer != null) {
                TextView homeTitle = text(tr("Home"), 21, INK);
                homeTitle.setGravity(Gravity.CENTER);
                homeTitle.setPadding(0, dp(6), 0, dp(16));
                body.addView(homeTitle, new LinearLayout.LayoutParams(-1, -2));
            }
            if (screen.getBoolean("task_canvas") && controls.length() > 0) {
                renderTaskComposer(body, controls);
            } else {
                addControls(body, controls, welcome);
            }
            scrolling.addView(body);
            LinearLayout.LayoutParams scrollLayout = new LinearLayout.LayoutParams(-1, 0, 1);
            scrollLayout.gravity = Gravity.CENTER_HORIZONTAL;
            panel.addView(scrolling, scrollLayout);

            View chatComposer = null;
            if (composer != null) {
                EditText edit = (EditText) control(composer.getJSONObject(0));
                if ("Home".equals(destination)) edit.setHint(tr("Message Home"));
                panel.setPadding(0, 0, 0, dp(13));
                chatComposer = addComposer(panel, edit, composer.getJSONObject(1), null, "Send message");
            }

            View footer = chatComposer;
            panel.addOnLayoutChangeListener((view, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
                int contentWidth = Math.min(right - left, dp(CONTENT_WIDTH_DP));
                setWidth(scrolling, contentWidth);
                if (footer != null) setWidth(footer, Math.max(0, contentWidth - dp(26)));
            });

            JSONArray tasks = screen.optJSONArray("task_sidebar");
            taskScroll = tasks == null ? null : taskList(tasks);
            drawer = signedIn ? navigationDrawer(destination, taskScroll != null) : null;
            if (drawer != null) {
                shell.addView(drawer, new FrameLayout.LayoutParams(-1, -1));
                root.addOnLayoutChangeListener((view, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) ->
                        arrangeNavigation(right - left));
            }
            setDrawerOpen(signedIn && drawerOpen);

            setContentView(root);
            EditText editor = editors.get(focused);
            if (editor != null) {
                editor.setSelection(Math.max(0, Math.min(cursor, editor.getText().length())));
                editor.requestFocus();
            } else {
                root.requestFocus();
            }
            boolean scrollToBottom = screen.getBoolean("tail") && !welcome && followTail;
            scrolling.post(() -> scrolling.scrollTo(0, scrollToBottom ? body.getHeight() : contentOffset));
            if (taskScroll != null && taskOffset != 0) {
                ScrollView sidebar = taskScroll;
                sidebar.post(() -> sidebar.scrollTo(0, taskOffset));
            }
        } catch (JSONException error) {
            throw new IllegalStateException(error);
        }
    }

    private void restoreDraft(JSONArray controls, Map<String, String> draft) throws JSONException {
        for (int i = 0; i < controls.length(); i++) {
            JSONObject control = controls.getJSONObject(i);
            String value = draft.get(control.optString("id"));
            if (value == null) continue;
            switch (control.getString("kind")) {
                case "input": control.put("text", value); break;
                case "choice": control.put("value", value); break;
                case "check": control.put("checked", Boolean.parseBoolean(value)); break;
            }
        }
    }

    private void setDrawerOpen(boolean open) {
        drawerOpen = open;
        if (drawer != null) drawer.setVisibility(open ? View.VISIBLE : View.GONE);
        if (workspaceView != null) workspaceView.setImportantForAccessibility(open
                ? View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS : View.IMPORTANT_FOR_ACCESSIBILITY_AUTO);
    }

    private static void setWidth(View view, int width) {
        ViewGroup.LayoutParams layout = view.getLayoutParams();
        if (layout.width != width) {
            layout.width = width;
            view.setLayoutParams(layout);
        }
    }

    private void arrangeNavigation(int width) {
        tablet = width >= dp(TABLET_WIDTH_DP);
        LinearLayout drawerPanel = (LinearLayout) drawer.getChildAt(1);
        int drawerWidth = taskScroll == null ? Math.min(dp(248), (int) (width * 0.78))
                : Math.min(dp(325), width - dp(24));
        setWidth(drawerPanel, Math.max(0, drawerWidth));
        setWidth(tabletTasks, Math.min(dp(265), width / 3));
        if (taskScroll != null) {
            ViewGroup host = tablet ? tabletTasks : drawerPanel;
            if (taskScroll.getParent() != host) {
                if (taskScroll.getParent() instanceof ViewGroup) {
                    ((ViewGroup) taskScroll.getParent()).removeView(taskScroll);
                }
                if (tablet) tabletTasks.addView(taskScroll, new FrameLayout.LayoutParams(-1, -1));
                else drawerPanel.addView(taskScroll, new LinearLayout.LayoutParams(0, -1, 1));
            }
        }
        if (tablet) setDrawerOpen(false);
        updateTabletNavigation();
    }

    private void updateTabletNavigation() {
        boolean visible = tablet && tabletNavigationVisible;
        tabletRail.setVisibility(visible ? View.VISIBLE : View.GONE);
        tabletTasks.setVisibility(visible && taskScroll != null ? View.VISIBLE : View.GONE);
    }

    private void toggleDrawer() {
        if (tablet) {
            tabletNavigationVisible = !tabletNavigationVisible;
            updateTabletNavigation();
            return;
        }
        setDrawerOpen(!drawerOpen);
        if (drawerOpen && drawer != null) {
            View panel = drawer.getChildAt(1);
            panel.setTranslationX(-panel.getLayoutParams().width);
            panel.animate().translationX(0).setDuration(180).start();
        }
    }

    private ScrollView taskList(JSONArray tasks) throws JSONException {
        ScrollView list = new ScrollView(this);
        list.setFillViewport(true);
        LinearLayout rows = column();
        rows.setPadding(dp(8), dp(7), dp(8), dp(9));
        addControls(rows, tasks, false);
        list.addView(rows);
        return list;
    }

    private FrameLayout navigationDrawer(String destination, boolean hasTasks) {
        FrameLayout overlay = new FrameLayout(this);
        View backdrop = new View(this);
        backdrop.setBackgroundColor(0x59000000);
        backdrop.setContentDescription(tr("Close navigation"));
        backdrop.setOnClickListener(view -> setDrawerOpen(false));
        overlay.addView(backdrop, new FrameLayout.LayoutParams(-1, -1));
        LinearLayout panel = new LinearLayout(this);
        panel.setBackgroundColor(SIDEBAR);
        panel.setElevation(dp(10));
        panel.addView(navigation(destination, !hasTasks), new LinearLayout.LayoutParams(hasTasks ? dp(52) : -1, -1));
        overlay.addView(panel, new FrameLayout.LayoutParams(0, -1, Gravity.START));
        return overlay;
    }

    private LinearLayout navigation(String destination, boolean labeled) {
        LinearLayout rail = column();
        rail.setPadding(dp(4), dp(8), dp(4), dp(8));
        ScrollView scroll = new ScrollView(this);
        scroll.setVerticalScrollBarEnabled(false);
        LinearLayout destinations = column();
        scroll.addView(destinations);
        rail.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1));
        for (String name : new String[]{"Home", "Tasks", "Applications", "Plugins", "Drivers", "Settings", "Disconnect"}) {
            LinearLayout parent = name.equals("Disconnect") ? rail : destinations;
            Runnable activate = () -> submit(name.equals("Disconnect") ? "disconnect"
                    : name.equals("Tasks") ? "task_canvas" : "open:" + name);
            boolean selected = destination.equals(name);
            LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(labeled ? -1 : dp(44), dp(44));
            layout.bottomMargin = dp(4);
            if (labeled) {
                LinearLayout row = new LinearLayout(this);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(5), 0, dp(10), 0);
                row.setBackground(touchSurface(selected ? SELECTED : SIDEBAR, 10));
                row.setOnClickListener(view -> activate.run());
                row.setContentDescription(tr(name));
                ImageView icon = new ImageView(this);
                icon.setImageDrawable(new Symbol(name, INK));
                icon.setPadding(dp(8), dp(8), dp(8), dp(8));
                row.addView(icon, new LinearLayout.LayoutParams(dp(36), dp(36)));
                row.addView(text(tr(name), 15, INK));
                parent.addView(row, layout);
            } else {
                parent.addView(iconButton(name, selected, activate), layout);
            }
        }
        return rail;
    }

    private ImageButton iconButton(String label, boolean selected, Runnable activate) {
        ImageButton button = new ImageButton(this);
        button.setContentDescription(tr(label));
        button.setImageDrawable(new Symbol(label, INK));
        button.setScaleType(ImageView.ScaleType.FIT_CENTER);
        button.setPadding(dp(12), dp(12), dp(12), dp(12));
        button.setBackground(touchSurface(selected ? 0xffdfdfe1 : 0x00ffffff, 10));
        button.setOnClickListener(view -> activate.run());
        return button;
    }

    private void renderTaskComposer(LinearLayout body, JSONArray controls) throws JSONException {
        TextView prompt = text(controls.getJSONObject(0).getString("text"), 20, INK);
        prompt.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        prompt.setGravity(Gravity.CENTER);
        prompt.setPadding(0, dp(9), 0, dp(22));
        body.addView(prompt, new LinearLayout.LayoutParams(-1, -2));
        LinearLayout context = new LinearLayout(this);
        context.setPadding(dp(9), dp(3), dp(9), dp(3));
        context.setBackground(surface(BACKGROUND, 14));
        LinearLayout.LayoutParams contextLayout = new LinearLayout.LayoutParams(-1, -2);
        contextLayout.setMargins(dp(9), 0, dp(9), 0);
        body.addView(context, contextLayout);
        LinearLayout options = column();
        options.setPadding(dp(9), dp(8), dp(9), 0);
        options.setVisibility(taskOptions ? View.VISIBLE : View.GONE);
        EditText message = null;
        JSONObject action = null;
        for (int index = 1; index < controls.length(); index++) {
            JSONObject item = controls.getJSONObject(index);
            if (item.getString("kind").equals("choice")) {
                View chooser = control(item);
                context.addView(chooser, new LinearLayout.LayoutParams(0, -2, 1));
            } else if (item.optString("id").equals("text")) {
                message = (EditText) control(item);
            } else if (item.getString("kind").equals("button")) {
                action = item;
            } else {
                options.addView(control(item), new LinearLayout.LayoutParams(-1, -2));
            }
        }
        if (message != null && action != null) {
            message.setHint(tr("Message Octopus"));
            addComposer(body, message, action, options, "Start Task");
            body.addView(options);
        }
    }

    private LinearLayout addComposer(LinearLayout parent, EditText edit, JSONObject action,
            LinearLayout options, String label) throws JSONException {
        LinearLayout box = column();
        box.setBackground(outline(0xffffffff, 16));
        box.setPadding(dp(9), dp(5), dp(5), dp(3));
        box.setElevation(dp(2));
        edit.setBackground(null);
        edit.setPadding(dp(3), dp(8), dp(5), dp(3));
        edit.setMinHeight(dp(43));
        edit.setGravity(Gravity.TOP | Gravity.START);
        box.addView(edit, new LinearLayout.LayoutParams(-1, -2));
        LinearLayout actions = new LinearLayout(this);
        actions.setGravity(Gravity.CENTER_VERTICAL);
        if (options != null) actions.addView(iconButton("Task options", taskOptions, () -> {
            taskOptions = !taskOptions;
            options.setVisibility(taskOptions ? View.VISIBLE : View.GONE);
        }), new LinearLayout.LayoutParams(dp(40), dp(40)));
        actions.addView(new View(this), new LinearLayout.LayoutParams(0, 1, 1));
        ImageButton send = iconButton(label, false, () -> {
            if (edit.getText().toString().trim().length() > 0) submit(action.optString("event"));
        });
        send.setImageDrawable(new Symbol("Send", 0xffffffff));
        send.setBackground(touchSurface(action.getBoolean("enabled") ? INK : MUTED, 20));
        send.setEnabled(action.getBoolean("enabled"));
        actions.addView(send, new LinearLayout.LayoutParams(dp(40), dp(40)));
        box.addView(actions);
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, -2);
        if (options == null) {
            layout.setMargins(dp(13), 0, dp(13), 0);
            layout.gravity = Gravity.CENTER_HORIZONTAL;
        }
        parent.addView(box, layout);
        return box;
    }

    private void addMark(LinearLayout parent) {
        ImageView image = new ImageView(this);
        int mark = getResources().getIdentifier("octopus_glyph", "drawable", getPackageName());
        image.setImageResource(mark);
        image.setColorFilter(0xffdadadc);
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(dp(46), dp(46));
        layout.gravity = Gravity.CENTER_HORIZONTAL;
        layout.topMargin = dp(13);
        parent.addView(image, layout);
    }

    private void addControls(LinearLayout parent, JSONArray controls, boolean welcome) throws JSONException {
        for (int i = 0; i < controls.length(); i++) {
            View view = control(controls.getJSONObject(i));
            if (i == 0 && welcome && view instanceof TextView) {
                TextView prompt = (TextView) view;
                prompt.setGravity(Gravity.CENTER);
                prompt.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
            }
            LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, -2);
            layout.bottomMargin = dp(6);
            parent.addView(view, layout);
        }
    }

    private View control(JSONObject item) throws JSONException {
        String kind = item.getString("kind");
        switch (kind) {
            case "section": {
                LinearLayout row = new LinearLayout(this);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(8), dp(3), 0, 0);
                String label = item.getString("label");
                TextView title = text(label, 13, MUTED);
                title.setTypeface(Typeface.DEFAULT_BOLD);
                if (android.os.Build.VERSION.SDK_INT >= 28) title.setAccessibilityHeading(true);
                row.addView(title, new LinearLayout.LayoutParams(0, -2, 1));
                View add = control(item.getJSONObject("action"));
                add.setContentDescription(item.getString("add_label"));
                row.addView(add, new LinearLayout.LayoutParams(dp(44), dp(44)));
                return row;
            }
            case "note": {
                boolean quiet = item.getBoolean("quiet");
                TextView note = text(item.getString("text"), quiet ? 13 : 18, quiet ? MUTED : INK);
                note.setPadding(dp(8), dp(7), dp(8), dp(5));
                return note;
            }
            case "button":
                return button(item.getString("label"), item.getString("event"), item.getBoolean("enabled"));
            case "input": {
                EditText edit = new EditText(this);
                edit.setTextLocale(Locale.forLanguageTag(localeTag));
                edit.setTextSize(16);
                edit.setTextColor(INK);
                edit.setHintTextColor(MUTED);
                edit.setHint(item.getString("hint"));
                edit.setSaveEnabled(false);
                int mode = InputType.TYPE_CLASS_TEXT;
                switch (item.getString("mode")) {
                    case "url": mode |= InputType.TYPE_TEXT_VARIATION_URI; break;
                    case "password": mode |= InputType.TYPE_TEXT_VARIATION_PASSWORD; break;
                    case "multiline": mode |= InputType.TYPE_TEXT_FLAG_MULTI_LINE; break;
                }
                edit.setInputType(mode);
                edit.setMaxLines(6);
                edit.setText(item.getString("text"));
                String id = item.getString("id");
                fields.put(id, () -> edit.getText().toString());
                editors.put(id, edit);
                return edit;
            }
            case "check": {
                CheckBox box = new CheckBox(this);
                box.setText(item.getString("label"));
                box.setChecked(item.getBoolean("checked"));
                fields.put(item.getString("id"), () -> Boolean.toString(box.isChecked()));
                return box;
            }
            case "choice": {
                LinearLayout group = column();
                group.addView(text(item.getString("caption"), 13, MUTED));
                Spinner list = new Spinner(this, Spinner.MODE_DROPDOWN);
                JSONArray options = item.getJSONArray("choices");
                List<String> labels = new ArrayList<>();
                List<String> keys = new ArrayList<>();
                for (int i = 0; i < options.length(); i++) {
                    keys.add(options.getJSONObject(i).getString("key"));
                    labels.add(options.getJSONObject(i).getString("label"));
                }
                ArrayAdapter<String> adapter = new ArrayAdapter<>(this, android.R.layout.simple_spinner_item, labels);
                adapter.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);
                list.setAdapter(adapter);
                list.setSelection(Math.max(0, keys.indexOf(item.getString("value"))));
                fields.put(item.getString("id"), () -> {
                    int position = list.getSelectedItemPosition();
                    return position >= 0 ? keys.get(position) : "";
                });
                group.addView(list);
                return group;
            }
            case "browser_link": {
                Button link = button(item.getString("label"), "", true);
                Uri url = Uri.parse(item.getString("url"));
                link.setOnClickListener(view -> {
                    try {
                        startActivity(new Intent(Intent.ACTION_VIEW, url));
                    } catch (ActivityNotFoundException error) {
                        Toast.makeText(this, tr("No browser is available"), Toast.LENGTH_LONG).show();
                    }
                });
                return link;
            }
            case "copy": {
                Button copy = button(item.getString("label"), "", true);
                String value = item.getString("value");
                copy.setOnClickListener(view -> {
                    ClipboardManager clipboard = getSystemService(ClipboardManager.class);
                    if (clipboard != null) clipboard.setPrimaryClip(ClipData.newPlainText(tr("Copy device code"), value));
                });
                return copy;
            }
            case "message": {
                LinearLayout bubble = column();
                String style = item.getString("style");
                if (style.equals("user")) bubble.setBackground(surface(0xffeeeeef, 14));
                bubble.setPadding(dp(12), dp(8), dp(12), dp(10));
                bubble.addView(text(item.getString("speaker"), 12, MUTED));
                TextView value = text(item.getString("text"), 16, style.equals("error") ? 0xff9a2330 : INK);
                value.setTextIsSelectable(true);
                if (style.equals("tool")) value.setTypeface(Typeface.MONOSPACE);
                bubble.addView(value);
                return bubble;
            }
            default: throw new IllegalArgumentException("Unknown native control " + kind);
        }
    }

    private LinearLayout column() {
        LinearLayout layout = new LinearLayout(this);
        layout.setOrientation(LinearLayout.VERTICAL);
        return layout;
    }

    private TextView text(String value, int size, int color) {
        TextView view = new TextView(this);
        view.setText(value);
        view.setTextLocale(Locale.forLanguageTag(localeTag));
        view.setTextSize(size);
        view.setTextColor(color);
        return view;
    }

    private Button button(String title, String event, boolean enabled) {
        Button view = new Button(this);
        view.setText(title);
        view.setAllCaps(false);
        view.setMinHeight(dp(44));
        view.setMinimumWidth(dp(44));
        view.setTextColor(enabled ? INK : MUTED);
        boolean row = event.startsWith("project:") || event.startsWith("task:")
                || event.startsWith("task_project:") || event.startsWith("open:");
        view.setBackground(touchSurface(row || title.equals("+") ? 0x00ffffff : SELECTED, 10));
        if (row) {
            view.setSingleLine(true);
            view.setEllipsize(android.text.TextUtils.TruncateAt.END);
            view.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
            view.setPadding(dp(13), 0, dp(13), 0);
        }
        view.setEnabled(enabled);
        view.setOnClickListener(selected -> submit(event));
        return view;
    }

    private GradientDrawable surface(int color, int radius) {
        GradientDrawable background = new GradientDrawable();
        background.setColor(color);
        background.setCornerRadius(dp(radius));
        return background;
    }

    private GradientDrawable outline(int color, int radius) {
        GradientDrawable background = surface(color, radius);
        background.setStroke(dp(1), BORDER);
        return background;
    }

    private RippleDrawable touchSurface(int color, int radius) {
        return new RippleDrawable(ColorStateList.valueOf(0x221b1e21), surface(color, radius),
                surface(0xffffffff, radius));
    }

    private int dp(float value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private static final class Symbol extends Drawable {
        private final String name;
        private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

        Symbol(String name, int color) {
            this.name = name;
            paint.setColor(color);
            paint.setStyle(Paint.Style.STROKE);
            paint.setStrokeWidth(1.6f);
            paint.setStrokeCap(Paint.Cap.ROUND);
            paint.setStrokeJoin(Paint.Join.ROUND);
        }

        @Override public void draw(Canvas canvas) {
            canvas.save();
            canvas.translate(getBounds().left, getBounds().top);
            canvas.scale(getBounds().width() / 24f, getBounds().height() / 24f);
            switch (name) {
                case "Language":
                    canvas.drawCircle(12, 12, 8, paint);
                    canvas.drawOval(8, 4, 16, 20, paint);
                    canvas.drawLine(4, 12, 20, 12, paint);
                    break;
                case "Navigation":
                    canvas.drawRoundRect(3, 5, 21, 19, 2, 2, paint);
                    canvas.drawLine(9, 5, 9, 19, paint);
                    break;
                case "Home":
                    line(canvas, 3, 11, 12, 4, 21, 11, 19, 11, 19, 20, 14, 20, 14, 15,
                            10, 15, 10, 20, 5, 20, 5, 11, 3, 11);
                    break;
                case "Tasks":
                    canvas.drawRoundRect(6, 4, 18, 21, 2, 2, paint);
                    canvas.drawRoundRect(9, 2, 15, 6, 1, 1, paint);
                    line(canvas, 9, 10, 15, 10);
                    line(canvas, 9, 14, 15, 14);
                    line(canvas, 9, 17, 13, 17);
                    break;
                case "Applications":
                    for (int x : new int[]{4, 13}) for (int y : new int[]{4, 13}) {
                        canvas.drawRoundRect(x, y, x + 7, y + 7, 1.5f, 1.5f, paint);
                    }
                    break;
                case "Plugins":
                    line(canvas, 4, 8, 9, 8, 9, 4, 14, 4, 14, 8, 20, 8, 20, 14,
                            16, 14, 16, 19, 10, 19, 10, 16, 4, 16, 4, 8);
                    break;
                case "Settings":
                    canvas.drawLine(5, 7, 19, 7, paint);
                    canvas.drawLine(5, 12, 19, 12, paint);
                    canvas.drawLine(5, 17, 19, 17, paint);
                    canvas.drawLine(10, 5, 10, 9, paint);
                    canvas.drawLine(15, 10, 15, 14, paint);
                    canvas.drawLine(8, 15, 8, 19, paint);
                    break;
                case "Drivers":
                    line(canvas, 8, 4, 8, 9);
                    line(canvas, 16, 4, 16, 9);
                    line(canvas, 6, 9, 18, 9, 17, 14, 14, 17, 10, 17, 7, 14, 6, 9);
                    line(canvas, 12, 17, 12, 21);
                    break;
                case "Disconnect":
                    line(canvas, 12, 4, 5, 4, 5, 20, 12, 20);
                    line(canvas, 10, 12, 20, 12);
                    line(canvas, 16, 8, 20, 12, 16, 16);
                    break;
                case "Send":
                    line(canvas, 6, 11, 12, 5, 18, 11);
                    line(canvas, 12, 5, 12, 19);
                    break;
                default:
                    line(canvas, 5, 12, 19, 12);
                    line(canvas, 12, 5, 12, 19);
            }
            canvas.restore();
        }

        private void line(Canvas canvas, float... points) {
            Path path = new Path();
            path.moveTo(points[0], points[1]);
            for (int index = 2; index < points.length; index += 2) path.lineTo(points[index], points[index + 1]);
            canvas.drawPath(path, paint);
        }

        @Override public void setAlpha(int alpha) { paint.setAlpha(alpha); }
        @Override public void setColorFilter(ColorFilter filter) { paint.setColorFilter(filter); }
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    private static native long open();
    private static native void close(long id);
    private static native String frame(long id);
    private static native String localize(long id, String tag);
    private static native String translate(String tag, String english);
    private static native String event(long id, String name, String fields);
    private static native boolean fetch(long id);
}
