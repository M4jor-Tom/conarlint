import com.google.gson.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.sonar.check.Rule;
import org.sonar.plugins.python.api.*;
import org.sonar.plugins.python.api.project.configuration.ProjectConfiguration;
import org.sonar.python.SubscriptionVisitor;
import org.sonar.python.TestPythonVisitorRunner;
import org.sonar.python.caching.CacheContextImpl;
import org.sonar.python.checks.OpenSourceCheckList;
import org.sonar.python.semantic.SymbolUtils;

class SonarPython {
  public static void main(String[] args) throws Exception {
    var checks = new OpenSourceCheckList().getChecks().filter(PythonCheck.class::isAssignableFrom).toList();
    if (Arrays.equals(args, new String[]{"--rules"})) {
      System.out.println(new Gson().toJson(checks.stream().map(cls -> "python:" + cls.getAnnotation(Rule.class).key()).sorted().toList()));
      return;
    }
    var input = new InputStreamReader(System.in, StandardCharsets.UTF_8);
    var paths = new Gson().fromJson(input, String[].class);
    var files = Arrays.stream(paths).map(File::new).map(File::getAbsoluteFile).toList();
    var root = new File("").getAbsoluteFile();
    var roots = TestPythonVisitorRunner.computePackageRoots(files, root);
    var symbols = TestPythonVisitorRunner.globalSymbols(files, roots);
    var subscriptions = new ArrayList<PythonSubscriptionCheck>();
    var visitors = new ArrayList<PythonCheck>();
    for (var cls : checks) {
      var check = (PythonCheck) cls.getDeclaredConstructor().newInstance();
      if (check instanceof PythonSubscriptionCheck sub) subscriptions.add(sub);
      else visitors.add(check);
    }
    var output = new TreeMap<String, JsonArray>();
    for (int i = 0; i < paths.length; i++) {
      var file = files.get(i);
      var ctx = TestPythonVisitorRunner.createContext(file, root, SymbolUtils.pythonPackageName(file, roots), symbols,
          CacheContextImpl.dummyCache(), new ProjectConfiguration());
      for (var check : visitors) check.scanFile(ctx);
      SubscriptionVisitor.analyze(subscriptions, ctx);
      var rows = new JsonArray();
      for (var issue : ctx.getIssues()) {
        var loc = issue.primaryLocation();
        var row = new JsonObject();
        row.addProperty("rule", "python:" + issue.check().getClass().getAnnotation(Rule.class).key());
        row.addProperty("message", loc.message());
        if (loc.startLineOffset() != IssueLocation.UNDEFINED_OFFSET) {
          row.addProperty("startLine", loc.startLine()); row.addProperty("startColumn", loc.startLineOffset());
          row.addProperty("endLine", loc.endLine()); row.addProperty("endColumn", loc.endLineOffset());
        } else if (loc.startLine() != IssueLocation.UNDEFINED_LINE) row.addProperty("line", loc.startLine());
        rows.add(row);
      }
      output.put(paths[i], rows);
    }
    System.out.println(new Gson().toJson(output));
  }
}
