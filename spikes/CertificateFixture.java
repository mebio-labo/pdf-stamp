import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyStore;
import java.security.cert.X509Certificate;
import org.apache.pdfbox.Loader;
import org.apache.pdfbox.pdmodel.encryption.AccessPermission;
import org.apache.pdfbox.pdmodel.encryption.PublicKeyProtectionPolicy;
import org.apache.pdfbox.pdmodel.encryption.PublicKeyRecipient;

class CertificateFixture {
    public static void main(String[] args) throws Exception {
        var input = Path.of(args[0]).toFile();
        var output = Path.of(args[1]).toFile();
        var keyStorePath = Path.of(args[2]);
        var keyStore = KeyStore.getInstance("PKCS12");
        try (var stream = Files.newInputStream(keyStorePath)) {
            keyStore.load(stream, "fixture-only".toCharArray());
        }

        var recipient = new PublicKeyRecipient();
        recipient.setX509((X509Certificate) keyStore.getCertificate("pdfstamp"));
        recipient.setPermission(new AccessPermission());
        var policy = new PublicKeyProtectionPolicy();
        policy.setEncryptionKeyLength(256);
        policy.addRecipient(recipient);
        try (var document = Loader.loadPDF(input)) {
            document.protect(policy);
            document.save(output);
        }
        try (var stream = Files.newInputStream(keyStorePath);
             var document = Loader.loadPDF(output, "fixture-only", stream, "pdfstamp")) {
            if (!document.isEncrypted() || document.getNumberOfPages() != 2) {
                throw new IllegalStateException("Certificate fixture failed to round-trip");
            }
            System.out.println("Verified certificate encryption: " + document.getEncryption().getFilter());
        }
    }
}
