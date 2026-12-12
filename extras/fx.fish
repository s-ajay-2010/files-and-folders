# fx for fish: run the file explorer, then cd to the folder you were in when
# you quit. Uses your `cd`, so with `zoxide init fish --cmd cd` zoxide learns
# the folder too. Install: cp extras/fx.fish ~/.config/fish/functions/
function fx --description 'File explorer; cd to its last folder on quit'
    set -l tmp (mktemp -t fx-choosedir.XXXXXX)
    if command -q fx
        command fx --choosedir $tmp $argv
    else
        /home/ajay/files-and-folders/bin/fx --choosedir $tmp $argv
    end
    set -l code $status
    set -l dir (cat $tmp 2>/dev/null)
    rm -f $tmp
    if test -n "$dir"; and test -d "$dir"; and test "$dir" != "$PWD"
        cd $dir
    end
    return $code
end
