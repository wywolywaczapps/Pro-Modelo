package app.real.studio;

/** The Rust side (src/mobile.rs). Everything but init runs on the drawing thread. */
final class Core {
    static { System.loadLibrary("real"); }
    static native void init(Object context, String settings, String projects, String scratch);
    static native void start();
    static native void resize(float w, float h, float scale, float left, float top, float right, float bottom);
    static native void touch(int phase, int id, float x, float y);
    static native void text(String s);
    static native void key(int k);
    static native void picked(String kind, String path);
    static native void pause();
    static native boolean work();
    static native int frame();
    static native String ask();

    /** Pictures out of a video only the phone can read. Leaves 0.jpg, 1.jpg and so on in dir and returns the seconds between them, or 0. */
    static float stills(String path, String dir, int most, float fps, int side) {
        android.media.MediaMetadataRetriever r = new android.media.MediaMetadataRetriever();
        try {
            r.setDataSource(path);
            float secs = Long.parseLong(r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_DURATION)) / 1000f;
            // Each picture is looked up on its own, which is slow, so take fewer.
            most = Math.min(most, 80);
            float every = Math.max(1f / fps, secs / most);
            int n = 0;
            for (int i = 0; i < most && i * every < secs; i++) {
                android.graphics.Bitmap b = r.getFrameAtTime((long) (i * every * 1e6), android.media.MediaMetadataRetriever.OPTION_CLOSEST);
                if (b == null) break;
                float k = Math.min(1f, side / (float) Math.max(b.getWidth(), b.getHeight()));
                b = android.graphics.Bitmap.createScaledBitmap(b, Math.max(1, Math.round(b.getWidth() * k)), Math.max(1, Math.round(b.getHeight() * k)), true);
                try (java.io.FileOutputStream o = new java.io.FileOutputStream(new java.io.File(dir, n + ".jpg"))) { b.compress(android.graphics.Bitmap.CompressFormat.JPEG, 85, o); }
                n++;
            }
            return n > 0 ? every : 0;
        } catch (Exception e) { return 0; } finally { try { r.release(); } catch (Exception e) { /* already gone */ } }
    }
}
