package dev.octopus;

import android.app.Activity;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Bundle;
import android.os.Handler;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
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
    private static final int SELECTED = 0xffe7e7e9;
    private static final int BORDER = 0xffe2e2e3;
    private final Handler handler = new Handler();
    private final Map<String, Field> fields = new LinkedHashMap<>();
    private final Map<String, EditText> editors = new LinkedHashMap<>();
    private long state;
    private boolean signedIn;
    private boolean refreshing;
    private String queuedAction;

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
        display(frame(state), false);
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
        if (signedIn) submit("back");
        else super.onBackPressed();
    }

    private void submit(String name) {
        if (state == 0) return;
        boolean poll = name.equals("poll");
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
            root.setPadding(dp(5), 0, dp(8), dp(8));

            LinearLayout toolbar = new LinearLayout(this);
            toolbar.setGravity(Gravity.CENTER_VERTICAL);
            signedIn = screen.getBoolean("navigation");
            if (signedIn) {
                toolbar.addView(iconButton(android.R.drawable.ic_menu_sort_by_size,
                        "Navigation", "nav", false), new LinearLayout.LayoutParams(dp(44), dp(44)));
            }
            TextView heading = text(screen.getString("heading"), 18, INK);
            heading.setTypeface(Typeface.DEFAULT_BOLD);
            heading.setPadding(dp(7), dp(8), dp(7), dp(8));
            heading.setMaxLines(1);
            heading.setEllipsize(android.text.TextUtils.TruncateAt.END);
            toolbar.addView(heading, new LinearLayout.LayoutParams(0, -2, 1));
            JSONObject action = screen.optJSONObject("action");
            if (action != null) toolbar.addView(control(action));
            root.addView(toolbar, new LinearLayout.LayoutParams(-1, dp(52)));

            String error = screen.getString("error");
            if (!error.isEmpty()) {
                TextView detail = text(error, 14, 0xff9a2330);
                detail.setPadding(dp(12), dp(6), dp(12), dp(8));
                root.addView(detail);
            }

            LinearLayout workspace = new LinearLayout(this);
            root.addView(workspace, new LinearLayout.LayoutParams(-1, 0, 1));
            if (signedIn) {
                LinearLayout rail = navigationRail(screen.getString("destination"));
                rail.setVisibility(View.GONE);
                workspace.addView(rail, new LinearLayout.LayoutParams(dp(48), -1));
                root.addOnLayoutChangeListener((view, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom) -> {
                    int visibility = right - left >= dp(380) ? View.VISIBLE : View.GONE;
                    if (rail.getVisibility() != visibility) rail.setVisibility(visibility);
                });
            }
            LinearLayout panel = column();
            panel.setPadding(dp(12), dp(10), dp(12), dp(10));
            panel.setBackground(outline(PANEL, 14));
            workspace.addView(panel, new LinearLayout.LayoutParams(0, -1, 1));
            ScrollView scrolling = new ScrollView(this);
            scrolling.setFillViewport(true);
            scrolling.setVerticalScrollBarEnabled(false);
            LinearLayout body = column();
            boolean welcome = screen.getBoolean("welcome_mark");
            if (welcome) {
                if (screen.getBoolean("tail")) body.setGravity(Gravity.CENTER);
                addMark(body);
            }
            addControls(body, controls, welcome);
            scrolling.addView(body);
            panel.addView(scrolling, new LinearLayout.LayoutParams(-1, 0, 1));

            if (composer != null) {
                LinearLayout row = new LinearLayout(this);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBackground(outline(0xffffffff, 17));
                row.setPadding(dp(10), dp(4), dp(5), dp(4));
                EditText input = (EditText) control(composer.getJSONObject(0));
                input.setBackground(null);
                input.setPadding(0, dp(9), dp(5), dp(9));
                row.addView(input, new LinearLayout.LayoutParams(0, -2, 1));
                Button send = (Button) control(composer.getJSONObject(1));
                send.setTextColor(0xffffffff);
                send.setTextSize(21);
                send.setPadding(0, 0, 0, 0);
                send.setBackground(touchSurface(send.isEnabled() ? INK : MUTED, 22));
                send.setContentDescription("Send message");
                row.addView(send, new LinearLayout.LayoutParams(dp(44), dp(44)));
                panel.addView(row);
            }

            setContentView(root);
            EditText editor = editors.get(focused);
            if (editor != null) {
                editor.setSelection(Math.max(0, Math.min(cursor, editor.getText().length())));
                editor.requestFocus();
            } else {
                root.requestFocus();
            }
            if (screen.getBoolean("tail")) scrolling.post(() -> scrolling.scrollTo(0, body.getHeight()));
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

    private LinearLayout navigationRail(String destination) {
        LinearLayout rail = column();
        rail.setPadding(0, dp(4), dp(4), 0);
        String[] names = {"Home", "Tasks", "Applications", "Drivers"};
        int[] icons = {android.R.drawable.ic_menu_view, android.R.drawable.ic_menu_agenda,
                android.R.drawable.ic_menu_manage, android.R.drawable.ic_menu_preferences};
        for (int i = 0; i < names.length; i++) {
            LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(dp(44), dp(44));
            layout.bottomMargin = dp(4);
            rail.addView(iconButton(icons[i], names[i], "open:" + names[i], destination.equals(names[i])), layout);
        }
        return rail;
    }

    private ImageButton iconButton(int icon, String label, String event, boolean selected) {
        ImageButton button = new ImageButton(this);
        button.setContentDescription(label);
        button.setImageResource(icon);
        button.setColorFilter(INK);
        button.setScaleType(ImageView.ScaleType.FIT_CENTER);
        button.setPadding(dp(12), dp(12), dp(12), dp(12));
        button.setBackground(touchSurface(selected ? SELECTED : BACKGROUND, 10));
        button.setOnClickListener(view -> submit(event));
        return button;
    }

    private void addMark(LinearLayout parent) {
        ImageView image = new ImageView(this);
        int mark = getResources().getIdentifier("octopus_glyph", "drawable", getPackageName());
        image.setImageResource(mark);
        image.setColorFilter(0xffc9c9ca);
        LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(dp(54), dp(54));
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
                prompt.setTypeface(Typeface.DEFAULT_BOLD);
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
                add.setContentDescription("Add " + label.substring(0, label.length() - 1));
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
        view.setBackground(touchSurface(SELECTED, 10));
        if (event.startsWith("project:") || event.startsWith("task:") || event.startsWith("open:")) {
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
        return new RippleDrawable(ColorStateList.valueOf(0x221b1e21), surface(color, radius), null);
    }

    private int dp(float value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private static native long open();
    private static native void close(long id);
    private static native String frame(long id);
    private static native String event(long id, String name, String fields);
    private static native boolean fetch(long id);
}
