import com.google.gson.Gson;
import java.util.*;
import org.sonar.javascript.checks.CheckList;

// Export the released plugin's enabled local hooks and their default arguments at build time.
class SonarJsRules {
  public static void main(String[] args) throws Exception {
    var rules = new ArrayList<Object>();
    for (String lang : List.of("JS", "TS")) {
      var checks = lang.equals("JS") ? CheckList.getJavaScriptChecks() : CheckList.getTypeScriptChecks();
      for (var cls : checks) {
        var hook = cls.getDeclaredConstructor().newInstance();
        if (!hook.isEnabled()) continue;
        rules.add(Map.of("key", hook.eslintKey(), "language", "JS_TS_LANGUAGE_" + lang,
            "configurations", hook.configurations(), "blacklistedExtensions", hook.blacklistedExtensions(),
            "analysisModes", hook.analysisModes().stream().map(m -> "ANALYSIS_MODE_" + m).toList(),
            "fileTypeTargets", hook.targets().stream().map(t -> "FILE_TYPE_" + t).toList()));
      }
    }
    System.out.println(new Gson().toJson(rules));
  }
}
