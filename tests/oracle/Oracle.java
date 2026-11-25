import java.io.File;
import java.util.*;
import com.google.gson.*;
import org.sonar.check.Rule;
import org.sonar.plugins.python.api.*;
import org.sonar.python.SubscriptionVisitor;
import org.sonar.python.TestPythonVisitorRunner;
import org.sonar.python.checks.*;

class Oracle {
  static JsonObject location(IssueLocation l) {
    var j = new JsonObject();
    j.addProperty("message", l.message());
    if (l.startLineOffset() == IssueLocation.UNDEFINED_OFFSET) {
      if (l.startLine() == IssueLocation.UNDEFINED_LINE || l.endLineOffset() != IssueLocation.UNDEFINED_OFFSET) throw new IllegalStateException("Unexpected non-line location");
      j.addProperty("line", l.startLine());
    } else {
      j.addProperty("startLine", l.startLine()); j.addProperty("startColumn", l.startLineOffset());
      j.addProperty("endLine", l.endLine()); j.addProperty("endColumn", l.endLineOffset());
    }
    return j;
  }
  public static void main(String[] args) {
    var results = new JsonArray();
    for (PythonCheck check : List.of(new NestedConditionalExpressionCheck(), new TrailingWhitespaceCheck(), new OneStatementPerLineCheck(), new TooManyReturnsCheck())) {
      String key = check.getClass().getAnnotation(Rule.class).key();
      for (String name : List.of("valid", "invalid")) {
        var file = new File("goldens/" + key + "/" + name + ".py");
        var ctx = TestPythonVisitorRunner.createContext(file);
        if (check instanceof PythonSubscriptionCheck sub) SubscriptionVisitor.analyze(List.of(sub), ctx);
        else check.scanFile(ctx);
        var j = new JsonObject(); j.addProperty("rule", "python:" + key); j.addProperty("path", file.getPath());
        var issues = new JsonArray();
        for (var issue : ctx.getIssues()) {
          var primary = location(issue.primaryLocation());
          if (!issue.secondaryLocations().isEmpty()) {
            var secondary = new JsonArray(); issue.secondaryLocations().forEach(l -> secondary.add(location(l)));
            primary.add("secondary", secondary);
          }
          issues.add(primary);
        }
        j.add("issues", issues); results.add(j);
      }
    }
    System.out.println(new GsonBuilder().setPrettyPrinting().create().toJson(results));
  }
}
