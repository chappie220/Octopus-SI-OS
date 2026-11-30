package dev.octopus;

import android.app.Activity;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Bundle;
import android.os.Handler;
import android.text.InputType;
import android.view.Gravity;
import android.view.View;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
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

    private static final int INK = 0xff1b1c20;
    private static final int MUTED = 0xff5e6269;
    private static final int BACKGROUND = 0xffeeeeef;
    private final Handler handler = new Handler();
    private final Map<String, Field> fields = new LinkedHashMap<>();
    private final Map<String, EditText> editors = new LinkedHashMap<>();
    private long state;
    private boolean signedIn;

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
        getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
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
                new Thread(() -> {
                    if (fetch(current)) handler.post(() -> {
                        if (state == current) display(frame(current), name.equals("poll"));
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
        String draft = "";
        int cursor = 0;
        if (keepEditor) {
            View focus = getCurrentFocus();
            for (Map.Entry<String, EditText> entry : editors.entrySet()) {
                if (entry.getValue() == focus) {
                    focused = entry.getKey();
                    draft = entry.getValue().getText().toString();
                    cursor = entry.getValue().getSelectionStart();
                    break;
                }
            }
        }
        try {
            JSONObject screen = new JSONObject(json);
            fields.clear();
            editors.clear();
            LinearLayout root = column();
            root.setFocusableInTouchMode(true);
            root.setBackgroundColor(BACKGROUND);
            root.setPadding(dp(10), dp(4), dp(10), dp(10));

            LinearLayout toolbar = new LinearLayout(this);
            toolbar.setGravity(Gravity.CENTER_VERTICAL);
            signedIn = screen.getBoolean("navigation");
            if (signedIn) {
                Button menu = button("☰", "nav", true);
                menu.setContentDescription("Navigation");
                toolbar.addView(menu);
            }
            TextView heading = text(screen.getString("heading"), 21, INK);
            heading.setTypeface(Typeface.DEFAULT_BOLD);
            heading.setPadding(dp(12), dp(8), dp(12), dp(8));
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

            LinearLayout panel = column();
            panel.setPadding(dp(12), dp(10), dp(12), dp(10));
            panel.setBackground(surface(0xffffffff, 18));
            root.addView(panel, new LinearLayout.LayoutParams(-1, 0, 1));
            ScrollView scrolling = new ScrollView(this);
            scrolling.setFillViewport(true);
            LinearLayout body = column();
            addControls(body, screen.getJSONArray("body"));
            scrolling.addView(body);
            panel.addView(scrolling, new LinearLayout.LayoutParams(-1, 0, 1));

            JSONArray composer = screen.optJSONArray("composer");
            if (composer != null) {
                LinearLayout row = new LinearLayout(this);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBackground(surface(0xfff2f2f4, 16));
                row.setPadding(dp(8), dp(2), dp(4), dp(2));
                row.addView(control(composer.getJSONObject(0)), new LinearLayout.LayoutParams(0, -2, 1));
                View send = control(composer.getJSONObject(1));
                send.setContentDescription("Send message");
                row.addView(send);
                panel.addView(row);
            }

            setContentView(root);
            EditText editor = editors.get(focused);
            if (editor != null) {
                editor.setText(draft);
                editor.setSelection(Math.max(0, Math.min(cursor, draft.length())));
                editor.requestFocus();
            } else {
                root.requestFocus();
            }
            if (screen.getBoolean("tail")) scrolling.post(() -> scrolling.scrollTo(0, body.getHeight()));
        } catch (JSONException error) {
            throw new IllegalStateException(error);
        }
    }

    private void addControls(LinearLayout parent, JSONArray controls) throws JSONException {
        for (int i = 0; i < controls.length(); i++) {
            View view = control(controls.getJSONObject(i));
            LinearLayout.LayoutParams layout = new LinearLayout.LayoutParams(-1, -2);
            layout.bottomMargin = dp(6);
            parent.addView(view, layout);
        }
    }

    private View control(JSONObject item) throws JSONException {
        String kind = item.getString("kind");
        switch (kind) {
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

    private int dp(float value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private static native long open();
    private static native void close(long id);
    private static native String frame(long id);
    private static native String event(long id, String name, String fields);
    private static native boolean fetch(long id);
}
