package io.github.januszbit.brulion;

import java.nio.charset.StandardCharsets;

/**
 * JNI wrapper over {@code libbrulion_jni.so -> libbrulion_blood.so} used by the
 * Android Jetpack Compose shell and standalone JVM live integration tests.
 */
public final class BrulionJniBridge {
    public static final int STATUS_OK = 0;
    public static final int STATUS_INVALID_ARGUMENT = 1;
    public static final int STATUS_INVALID_UTF8 = 2;
    public static final int STATUS_RPC_ERROR = 3;
    public static final int STATUS_INTERNAL_ERROR = 4;
    public static final int STATUS_PANIC = 5;
    public static final int STATUS_BUFFER_TOO_SMALL = 6;
    public static final int STATUS_BUSY = 7;
    public static final int STATUS_UNSUPPORTED_PLATFORM = 8;

    public static final int PLATFORM_LINUX = 0;
    public static final int PLATFORM_MACOS = 1;
    public static final int PLATFORM_WINDOWS = 2;
    public static final int PLATFORM_ANDROID = 3;
    public static final int PLATFORM_IOS = 4;
    public static final int PLATFORM_WEB = 5;

    static {
        String explicitPath = System.getenv("BRULION_JNI_LIB");
        if (explicitPath != null && !explicitPath.isEmpty()) {
            System.load(explicitPath);
        } else {
            System.loadLibrary("brulion_jni");
        }
    }

    private BrulionJniBridge() {}

    /** Structured response returned by {@link #rpc(long, String, String)}. */
    public static final class RpcResult {
        public final int status;
        public final String json;

        public RpcResult(int status, String json) {
            this.status = status;
            this.json = json != null ? json : "";
        }

        public boolean isOk() {
            return status == STATUS_OK;
        }

        public boolean isRpcError() {
            return status == STATUS_RPC_ERROR;
        }

        public boolean isDelegatedToRustFfi() {
            return status == STATUS_RPC_ERROR && json.contains("delegate_rust_ffi");
        }

        @Override
        public String toString() {
            return "RpcResult{status=" + status + ", json=" + json + "}";
        }
    }

    private static native int nativeAbiVersion();

    private static native byte[] nativeVersion();

    private static native byte[] nativeDesignTokensJson();

    private static native long nativeOpenMemory(int platform, int[] outStatus);

    private static native long nativeOpenDisk(
        byte[] configDirUtf8,
        byte[] dataDirUtf8,
        int platform,
        int[] outStatus
    );

    private static native int nativeClose(long handle);

    private static native byte[] nativeRpcCall(
        long handle,
        byte[] methodUtf8,
        byte[] paramsUtf8,
        int[] outStatus
    );

    private static native byte[] nativePollEvents(long handle, int[] outStatus);

    private static native long nativePersistenceRev(long handle, int[] outStatus);

    private static native byte[] nativeHostCall(
        long handle,
        byte[] commandUtf8,
        byte[] paramsUtf8,
        int[] outStatus
    );

    private static native byte[] nativeUiAction(
        long handle,
        byte[] actionJsonUtf8,
        int[] outStatus
    );

    private static native byte[] nativeUiState(long handle, int[] outStatus);

    private static native byte[] nativeI18nTranslate(
        byte[] localeUtf8,
        byte[] keyUtf8,
        long count,
        int hasCount,
        int[] outStatus
    );

    public static int abiVersion() {
        return nativeAbiVersion();
    }

    public static String version() {
        byte[] bytes = nativeVersion();
        if (bytes == null) {
            throw new IllegalStateException("brulion_blood_version returned null");
        }
        return new String(bytes, StandardCharsets.UTF_8);
    }

    public static String designTokensJson() {
        byte[] bytes = nativeDesignTokensJson();
        if (bytes == null) {
            throw new IllegalStateException("brulion_blood_design_tokens_json returned null");
        }
        return new String(bytes, StandardCharsets.UTF_8);
    }

    public static long openMemory(int platform) {
        int[] st = new int[1];
        long handle = nativeOpenMemory(platform, st);
        if (st[0] != STATUS_OK || handle == 0L) {
            throw new IllegalStateException("openMemory failed: status=" + st[0]);
        }
        return handle;
    }

    public static long openDisk(String configDir, String dataDir, int platform) {
        int[] st = new int[1];
        byte[] cfg = configDir != null ? configDir.getBytes(StandardCharsets.UTF_8) : new byte[0];
        byte[] data = dataDir != null ? dataDir.getBytes(StandardCharsets.UTF_8) : new byte[0];
        long handle = nativeOpenDisk(cfg, data, platform, st);
        if (st[0] != STATUS_OK || handle == 0L) {
            throw new IllegalStateException("openDisk failed: status=" + st[0]);
        }
        return handle;
    }

    public static int close(long handle) {
        return nativeClose(handle);
    }

    public static RpcResult rpc(long handle, String method, String paramsJson) {
        if (method == null || method.isEmpty()) {
            throw new IllegalArgumentException("RPC method must be non-empty");
        }
        int[] st = new int[1];
        byte[] mBytes = method.getBytes(StandardCharsets.UTF_8);
        byte[] pBytes = (paramsJson != null && !paramsJson.isEmpty() ? paramsJson : "{}")
            .getBytes(StandardCharsets.UTF_8);
        byte[] out = nativeRpcCall(handle, mBytes, pBytes, st);
        String body = out != null ? new String(out, StandardCharsets.UTF_8) : "";
        return new RpcResult(st[0], body);
    }

    public static RpcResult hostCall(long handle, String command, String paramsJson) {
        if (command == null || command.isEmpty()) {
            throw new IllegalArgumentException("Host command must be non-empty");
        }
        int[] st = new int[1];
        byte[] cBytes = command.getBytes(StandardCharsets.UTF_8);
        byte[] pBytes = (paramsJson != null && !paramsJson.isEmpty() ? paramsJson : "{}")
            .getBytes(StandardCharsets.UTF_8);
        byte[] out = nativeHostCall(handle, cBytes, pBytes, st);
        String body = out != null ? new String(out, StandardCharsets.UTF_8) : "";
        return new RpcResult(st[0], body);
    }

    public static RpcResult uiAction(long handle, String actionJson) {
        if (actionJson == null || actionJson.isEmpty()) {
            throw new IllegalArgumentException("UI action JSON must be non-empty");
        }
        int[] st = new int[1];
        byte[] aBytes = actionJson.getBytes(StandardCharsets.UTF_8);
        byte[] out = nativeUiAction(handle, aBytes, st);
        String body = out != null ? new String(out, StandardCharsets.UTF_8) : "";
        return new RpcResult(st[0], body);
    }

    public static String uiState(long handle) {
        int[] st = new int[1];
        byte[] out = nativeUiState(handle, st);
        if (st[0] != STATUS_OK || out == null) {
            throw new IllegalStateException("uiState failed: status=" + st[0]);
        }
        return new String(out, StandardCharsets.UTF_8);
    }

    public static String i18nTranslate(String locale, String key, Long count) {
        int[] st = new int[1];
        byte[] locBytes = (locale != null ? locale : "en").getBytes(StandardCharsets.UTF_8);
        byte[] keyBytes = (key != null ? key : "").getBytes(StandardCharsets.UTF_8);
        long cVal = count != null ? count : 0L;
        int hasCount = count != null ? 1 : 0;
        byte[] out = nativeI18nTranslate(locBytes, keyBytes, cVal, hasCount, st);
        if (st[0] != STATUS_OK || out == null) {
            throw new IllegalStateException("i18nTranslate failed: status=" + st[0]);
        }
        return new String(out, StandardCharsets.UTF_8);
    }

    public static String pollEvents(long handle) {
        int[] st = new int[1];
        byte[] out = nativePollEvents(handle, st);
        if (st[0] != STATUS_OK || out == null) {
            throw new IllegalStateException("pollEvents failed: status=" + st[0]);
        }
        return new String(out, StandardCharsets.UTF_8);
    }

    public static long persistenceRev(long handle) {
        int[] st = new int[1];
        long rev = nativePersistenceRev(handle, st);
        if (st[0] != STATUS_OK) {
            throw new IllegalStateException("persistenceRev failed: status=" + st[0]);
        }
        return rev;
    }

    public static boolean verifyRustCryptoTcb(long handle) {
        RpcResult enc = rpc(handle, "encryption.status", "{}");
        RpcResult lock = rpc(handle, "lock.status", "{}");
        return enc.isDelegatedToRustFfi() && lock.isDelegatedToRustFfi();
    }

    private static void require(boolean cond, String message) {
        if (!cond) {
            throw new AssertionError("BrulionJniBridge self-test FAILED: " + message);
        }
    }

    /**
     * Live JVM integration self-test against {@code libbrulion_jni.so} + {@code libbrulion_blood.so}.
     */
    public static void main(String[] args) {
        int abi = abiVersion();
        require(abi == 1, "expected abiVersion() == 1, got " + abi);

        String ver = version();
        require(!ver.isEmpty(), "version() must be non-empty");

        String tokens = designTokensJson();
        require(tokens.contains("#000000") && tokens.contains("#ff7a66"),
            "designTokensJson() missing Nocny 2 tokens");

        long h = openMemory(PLATFORM_ANDROID);
        try {
            RpcResult vc = rpc(h, "vault.create", "{\"path\":\"/notatki-android\"}");
            require(vc.isOk() && vc.json.contains("\"open\":true"), "vault.create failed: " + vc);

            RpcResult pc = rpc(
                h,
                "page.create",
                "{\"path\":\"Notes/Android.md\",\"content\":\"# Brulion Android\\n- [ ] Sprawdzić JNI\\n\"}"
            );
            require(pc.isOk() && pc.json.contains("Notes/Android.md"), "page.create failed: " + pc);

            RpcResult sq = rpc(h, "search.query", "{\"query\":\"Android\"}");
            require(sq.isOk() && sq.json.contains("Notes/Android.md"), "search.query failed: " + sq);

            RpcResult tt = rpc(h, "tasks.toggle", "{\"pageId\":\"Notes/Android.md\",\"lineIdx\":1}");
            require(tt.isOk() && tt.json.contains("\"completed\":true"), "tasks.toggle failed: " + tt);

            // Fail-closed Rust-TCB cryptography delegation check
            RpcResult enc = rpc(h, "encryption.status", "{}");
            require(enc.isDelegatedToRustFfi(), "encryption.status must fail closed with delegate_rust_ffi: " + enc);
            require(verifyRustCryptoTcb(h), "verifyRustCryptoTcb() must hold for encryption.* & lock.*");

            // Phase N1+N2: unified host command, UI orchestration & i18n pluralization
            RpcResult hc = hostCall(h, "github_sync_now", "{}");
            require(hc.isRpcError() && hc.json.contains("host_tls_required"),
                "github_sync_now must fail closed with host_tls_required: " + hc);

            RpcResult ua = uiAction(
                h,
                "{\"action\":\"window_hold\",\"window_id\":\"main\",\"reason\":\"source\",\"dirty_path\":\"Łódź.md\"}"
            );
            require(ua.isOk() && ua.json.contains("Łódź.md"), "uiAction window_hold failed: " + ua);

            String uState = uiState(h);
            require(uState.contains("\"window_hold_count\":1"), "uiState missing window_hold_count: " + uState);

            String plTasks = i18nTranslate("pl", "count.tasks", 23L);
            require("23 zadania".equals(plTasks), "Expected Polish plural '23 zadania', got: " + plTasks);

            String events = pollEvents(h);
            require(events.startsWith("["), "pollEvents() must return JSON array, got: " + events);

            long rev = persistenceRev(h);
            require(rev >= 1L, "persistenceRev() expected >= 1, got " + rev);

            System.out.println(
                "PASS: BrulionJniBridge live JNI test (abi=" + abi
                    + " version=" + ver
                    + " rev=" + rev
                    + " eventsBytes=" + events.length()
                    + " cryptoTcb=delegate_rust_ffi"
                    + " hostCall=host_tls_required"
                    + " i18n='" + plTasks + "')"
            );
        } finally {
            int closeStatus = close(h);
            require(closeStatus == STATUS_OK, "close(h) failed: status=" + closeStatus);
        }
    }
}
