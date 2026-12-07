Output picker.mp4

Set Shell "bash"
Set FontFamily "JetBrains Mono"
Set FontSize 24
Set Width 1740
Set Height 624
Set Padding 20
Set Framerate 25
Set Theme {"name":"Cov","background":"#101319","foreground":"#e8eaf0","cursor":"#87d7ff","black":"#101319","red":"#e06c75","green":"#98c379","yellow":"#e5c07b","blue":"#61afef","magenta":"#c678dd","cyan":"#01acd7","white":"#e8eaf0"}

Hide
Type "export PS1='cov ❯ '; clear"
Enter
Sleep 300ms
Type "cov --config demo.toml tui --library Library --no-cache"
Enter
Sleep 1s
Show
Screenshot picker.png
Sleep 1s
Type "atlas"
Sleep 900ms
Ctrl+f
Sleep 500ms
Screenshot picker-filtered.png
Sleep 900ms
Ctrl+o
Sleep 500ms
Screenshot settings.png
Sleep 1400ms
Escape
Sleep 950ms
Hide
Ctrl+c
