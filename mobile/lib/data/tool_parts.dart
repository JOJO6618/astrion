/// A display-only projection. No session data or unfiltered payload reaches
/// widgets, clipboard callbacks or the conversation preview.
typedef ToolFormatter = ToolReport Function(bool chinese);

class ToolReport {
  final parameters = <ToolPart>[];
  final results = <ToolPart>[];
}

sealed class ToolPart {
  const ToolPart();
}

enum ToolStyle { plain, secondary, heading, code, markdown, error }

class ToolJson extends ToolPart {
  const ToolJson(this.value);
  final Object value;
}

class ToolText extends ToolPart {
  const ToolText(this.text, {this.label = '', this.style = ToolStyle.plain});
  final String text, label;
  final ToolStyle style;
}

class ToolStats extends ToolPart {
  const ToolStats(this.values);
  final List<String> values;
}

class ToolLink extends ToolPart {
  const ToolLink(this.url, this.title, this.snippet, this.date);
  final Uri url;
  final String title, snippet, date;
}

class ToolTask extends ToolPart {
  const ToolTask(this.title, this.done);
  final String title;
  final bool done;
}

/// The header copies the full text even when only a few rows are mounted.
class ToolCopy extends ToolPart {
  const ToolCopy(this.label, this.text);
  final String label, text;
}

class ToolLine extends ToolPart {
  const ToolLine(this.number, this.marker, this.text, {this.hit = false});
  final int? number;
  final String marker, text;
  final bool hit;
}
