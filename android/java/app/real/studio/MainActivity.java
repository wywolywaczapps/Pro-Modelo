package app.real.studio;

import android.app.Activity;
import android.content.*;
import android.database.Cursor;
import android.graphics.Insets;
import android.net.Uri;
import android.opengl.GLSurfaceView;
import android.os.*;
import android.provider.OpenableColumns;
import android.text.InputType;
import android.view.*;
import android.view.inputmethod.*;
import android.widget.Toast;
import java.io.*;
import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

public final class MainActivity extends Activity {
    private static final int OPEN = 1, IMPORT = 2, IMAGE = 3, GIVE = 4, SONG = 5, REFERENCE = 77;
    private Screen screen;
    private File projects, scratch;
    /** Finished file waiting for a place to go. */
    private String giving;

    @Override protected void onCreate(Bundle b) {
        super.onCreate(b);
        if (b != null) giving = b.getString("giving");
        projects = new File(getFilesDir(), "projects");
        scratch = new File(getCacheDir(), "scratch");
        Core.init(getApplicationContext(), new File(getFilesDir(), "settings").getPath(), projects.getPath(), scratch.getPath());
        if (Build.VERSION.SDK_INT >= 30) getWindow().setDecorFitsSystemWindows(false);
        screen = new Screen();
        setContentView(screen);
        screen.requestFocus();
    }
    @Override protected void onSaveInstanceState(Bundle b) { super.onSaveInstanceState(b); b.putString("giving", giving); }
    /** An AI may go on building once Real is off the screen. Set by the drawing thread. */
    private volatile boolean stay;
    private boolean away;
    private final Handler hands = new Handler(Looper.getMainLooper());
    private final Runnable work = this::work;
    @Override protected void onPause() {
        screen.queueEvent(Core::pause);
        screen.onPause();
        away = stay;
        if (away) { startForegroundService(new Intent(this, Stay.class)); hands.postDelayed(work, 250); }
        super.onPause();
    }
    @Override protected void onResume() { super.onResume(); rest(); screen.onResume(); }
    @Override protected void onDestroy() { rest(); super.onDestroy(); }
    /** The drawing thread still takes jobs while there is nothing to draw on. */
    private void work() { if (away) screen.queueEvent(() -> { final boolean on = Core.work(); hands.post(() -> { if (!away) return; if (on) hands.postDelayed(work, 250); else rest(); }); }); }
    private void rest() { away = false; hands.removeCallbacks(work); stopService(new Intent(this, Stay.class)); }
    @Override public void onBackPressed() { screen.send(() -> Core.key(2)); }

    /** Requests from the app: a word, or a word and a value after a colon. */
    private void ask(String q) {
        int i = q.indexOf(':');
        String what = i < 0 ? q : q.substring(0, i), v = i < 0 ? "" : q.substring(i + 1);
        try {
            switch (what) {
                case "open": pick(OPEN, "*/*", false); break;
                case "import": pick(IMPORT, "*/*", true); break;
                case "image": pick(IMAGE, "image/*", false); break;
                case "song": pick(SONG, "*/*", true); break;
                case "reference": pick(REFERENCE, "*/*", true); break;
                case "give":
                    giving = v;
                    startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE, new File(v).getName()), GIVE);
                    break;
                case "copy": ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).setPrimaryClip(ClipData.newPlainText("Real", v)); break;
                case "url": startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(v))); break;
                case "home": moveTaskToBack(true); break;
            }
        } catch (ActivityNotFoundException e) { say("This phone has no app for that"); }
    }
    private void pick(int code, String type, boolean many) {
        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type).putExtra(Intent.EXTRA_ALLOW_MULTIPLE, many).putExtra(Intent.EXTRA_MIME_TYPES, code == SONG ? new String[] {"audio/*", "video/*"} : code == REFERENCE ? new String[] {"image/*", "video/*"} : new String[] {type}), code);
    }
    private void say(String s) { runOnUiThread(() -> Toast.makeText(this, s, Toast.LENGTH_LONG).show()); }

    @Override protected void onActivityResult(int code, int result, Intent d) {
        if (result != RESULT_OK || d == null) return;
        final String give = giving;
        // Copying can take a while, so keep it off the main thread.
        new Thread(() -> {
            try {
                if (code == GIVE) {
                    if (give == null || d.getData() == null) return;
                    try (InputStream in = new FileInputStream(give); OutputStream out = getContentResolver().openOutputStream(d.getData(), "wt")) { copy(in, out); }
                    new File(give).delete();
                    say("Saved");
                } else if (d.getClipData() != null) { for (int i = 0; i < d.getClipData().getItemCount(); i++) take(code, d.getClipData().getItemAt(i).getUri()); }
                else if (d.getData() != null) take(code, d.getData());
            } catch (IOException | RuntimeException e) { say("Couldn't use that file"); }
        }).start();
    }
    private void take(int code, Uri u) throws IOException {
        String name = "file";
        try (Cursor c = getContentResolver().query(u, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) { if (c != null && c.moveToFirst() && c.getString(0) != null) name = c.getString(0); }
        // The name comes from another app, so keep only a plain file name.
        name = name.replaceAll("[/\\\\\\x00-\\x1f]", "_");
        if (name.startsWith(".")) name = "_" + name;
        if (code == OPEN && !name.toLowerCase().endsWith(".real")) { say("Pick a .real project. Use Import for other models"); return; }
        File to = new File(code == OPEN ? projects : scratch, name);
        for (int i = 2; code == OPEN && to.exists(); i++) to = new File(projects, name.substring(0, name.length() - 5) + " " + i + ".real");
        try (InputStream in = getContentResolver().openInputStream(u); OutputStream out = new FileOutputStream(to)) { copy(in, out); }
        final String path = to.getPath();
        screen.send(() -> Core.picked(code == OPEN ? "open" : code == IMAGE ? "image" : code == SONG ? "song" : code == REFERENCE ? "reference" : "import", path));
    }
    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] b = new byte[1 << 16];
        for (int n; (n = in.read(b)) > 0; ) out.write(b, 0, n);
    }

    private final class Screen extends GLSurfaceView implements GLSurfaceView.Renderer {
        private final Handler main = new Handler(Looper.getMainLooper());
        private final Runnable tick = this::requestRender;
        private float w = 1, h = 1, l, t, r, b;
        private boolean typing;

        Screen() {
            super(MainActivity.this);
            setEGLContextClientVersion(3);
            setEGLConfigChooser(8, 8, 8, 0, 0, 0);
            setPreserveEGLContextOnPause(true);
            setFocusable(true);
            setFocusableInTouchMode(true);
            setRenderer(this);
            setRenderMode(RENDERMODE_WHEN_DIRTY);
        }
        void send(Runnable x) { queueEvent(x); requestRender(); }
        private void size() { final float a = w, c = h, s = getResources().getDisplayMetrics().density, l = this.l, t = this.t, r = this.r, b = this.b; send(() -> Core.resize(a, c, s, l, t, r, b)); }

        @Override public WindowInsets onApplyWindowInsets(WindowInsets i) {
            if (Build.VERSION.SDK_INT >= 30) {
                Insets a = i.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                l = a.left; t = a.top; r = a.right; b = a.bottom;
                size();
            }
            return i;
        }
        @Override public void onSurfaceCreated(GL10 gl, EGLConfig c) { Core.start(); }
        @Override public void onSurfaceChanged(GL10 gl, int a, int c) { post(() -> { w = a; h = c; size(); }); Core.resize(a, c, getResources().getDisplayMetrics().density, l, t, r, b); }
        @Override public void onDrawFrame(GL10 gl) {
            int f = Core.frame();
            for (String q; (q = Core.ask()) != null; ) { final String s = q; main.post(() -> MainActivity.this.ask(s)); }
            if (((f & 2048) != 0) != stay) {
                stay = !stay;
                // Android shows that Real is working in the background only if it may send notifications.
                if (stay && Build.VERSION.SDK_INT >= 33) main.post(() -> { if (checkSelfPermission("android.permission.POST_NOTIFICATIONS") != android.content.pm.PackageManager.PERMISSION_GRANTED) requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, 9); });
            }
            boolean want = (f & 1024) != 0;
            if (want != typing) { typing = want; main.post(() -> keyboard(want)); }
            int wait = f & 1023;
            if (wait == 0) requestRender(); else { main.removeCallbacks(tick); main.postDelayed(tick, wait); }
        }
        private void keyboard(boolean on) {
            InputMethodManager m = (InputMethodManager) getSystemService(INPUT_METHOD_SERVICE);
            if (on) { requestFocus(); m.restartInput(this); m.showSoftInput(this, 0); } else m.hideSoftInputFromWindow(getWindowToken(), 0);
        }
        @Override public boolean onTouchEvent(MotionEvent e) {
            int a = e.getActionMasked(), i = e.getActionIndex();
            if (a == MotionEvent.ACTION_MOVE) { for (int k = 0; k < e.getPointerCount(); k++) touch(1, e.getPointerId(k), e.getX(k), e.getY(k)); }
            else if (a == MotionEvent.ACTION_DOWN || a == MotionEvent.ACTION_POINTER_DOWN) touch(0, e.getPointerId(i), e.getX(i), e.getY(i));
            else if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_POINTER_UP) {
                touch(2, e.getPointerId(i), e.getX(i), e.getY(i));
                // The keyboard may have been put away while a field was still being edited.
                if (typing) main.postDelayed(() -> { if (typing) keyboard(true); }, 80);
            }
            else if (a == MotionEvent.ACTION_CANCEL) for (int k = 0; k < e.getPointerCount(); k++) touch(3, e.getPointerId(k), e.getX(k), e.getY(k));
            return true;
        }
        private void touch(int phase, int id, float x, float y) { send(() -> Core.touch(phase, id, x, y)); }

        @Override public boolean onCheckIsTextEditor() { return typing; }
        @Override public InputConnection onCreateInputConnection(EditorInfo o) {
            o.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
            o.imeOptions = EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN;
            return new BaseInputConnection(this, false) {
                private String part = "";
                private void put(String s) {
                    final int n = part.codePointCount(0, part.length());
                    send(() -> { for (int i = 0; i < n; i++) Core.key(0); if (!s.isEmpty()) Core.text(s); });
                }
                @Override public boolean commitText(CharSequence s, int c) { put(s.toString()); part = ""; return true; }
                @Override public boolean setComposingText(CharSequence s, int c) { put(s.toString()); part = s.toString(); return true; }
                @Override public boolean finishComposingText() { part = ""; return true; }
                @Override public boolean deleteSurroundingText(int before, int after) { send(() -> { for (int i = 0; i < before; i++) Core.key(0); }); return true; }
                @Override public boolean performEditorAction(int a) { send(() -> Core.key(1)); return true; }
            };
        }
        @Override public boolean onKeyDown(int k, KeyEvent e) {
            if (k == KeyEvent.KEYCODE_DEL) { send(() -> Core.key(0)); return true; }
            if (k == KeyEvent.KEYCODE_ENTER) { send(() -> Core.key(1)); return true; }
            int c = e.getUnicodeChar();
            if (c > 31) { send(() -> Core.text(new String(Character.toChars(c)))); return true; }
            return super.onKeyDown(k, e);
        }
    }
}
