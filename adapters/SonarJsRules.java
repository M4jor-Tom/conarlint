import com.google.gson.Gson;
import java.util.*;
import org.sonar.javascript.checks.S3776;

// Verify the option signature against the shipped hook, not a catalog default.
class SonarJsRules {
  public static void main(String[] args) {
    var hook = new S3776();
    if (!hook.eslintKey().equals("S3776") || !hook.isEnabled() || !hook.configurations().equals(List.of(15)))
      throw new IllegalStateException("unexpected cognitive complexity hook");
    System.out.println(new Gson().toJson(Map.of("key", hook.eslintKey(),
        "blacklistedExtensions", hook.blacklistedExtensions(),
        "analysisModes", hook.analysisModes().stream().map(m -> "ANALYSIS_MODE_" + m).toList())));
  }
}
