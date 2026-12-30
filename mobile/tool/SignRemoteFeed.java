import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.Signature;

/** Sign the exact UTF-8 bytes published as releases.json. Never export the key. */
class SignRemoteFeed {
    public static void main(String[] args) throws Exception {
        if (args.length != 1 || !Path.of(args[0]).getFileName().toString().equals("releases.json")) {
            throw new IllegalArgumentException("Expected path to releases.json");
        }
        Path manifest = Path.of(args[0]);
        byte[] bytes = Files.readAllBytes(manifest);
        if (bytes.length == 0 || bytes.length > 256 * 1024) throw new IllegalArgumentException("Manifest size");
        KeyStore store = KeyStore.getInstance(Path.of(System.getenv("ANDROID_KEYSTORE_PATH")).toFile(),
            System.getenv("ANDROID_KEYSTORE_PASSWORD").toCharArray());
        String alias = System.getenv("ANDROID_KEY_ALIAS");
        Signature signer = Signature.getInstance("SHA256withRSA");
        signer.initSign((PrivateKey) store.getKey(alias, System.getenv("ANDROID_KEY_PASSWORD").toCharArray()));
        signer.update(bytes);
        byte[] signature = signer.sign();
        signer.initVerify(store.getCertificate(alias));
        signer.update(bytes);
        if (!signer.verify(signature)) throw new IllegalStateException("Could not verify release signature");
        Files.write(manifest.resolveSibling("releases.json.sig"), signature);
    }
}
