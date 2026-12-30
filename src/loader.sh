set -euo pipefail
unset JAVA_TOOL_OPTIONS JDK_JAVA_OPTIONS _JAVA_OPTIONS CLASSPATH
root=/mnt/server
# Wings mounts /tmp as a small tmpfs. Keep installer output on the disposable container disk.
scratch=$(mktemp -d /var/tmp/loader-XXXXXXXX)
cd "$scratch"
curl -qfsS --retry 2 --max-time 150 --max-filesize 67108864 "$url" -o installer.jar
echo "$digest  installer.jar" | sha256sum -c -
if [[ $kind == Quilt ]]; then
    [[ ${SERVER_JARFILE:-server.jar} == server.jar ]] || { echo 'Set SERVER_JARFILE to server.jar first'; exit 1; }
    java -jar installer.jar install server "$game" "$loader" --download-server
    cd server
    test -s server.jar && test -s quilt-server-launch.jar || exit 1
    mv server.jar minecraft.jar
    mv quilt-server-launch.jar server.jar
    echo 'serverJar=minecraft.jar' > quilt-server-launcher.properties
    files=(libraries minecraft.jar quilt-server-launcher.properties server.jar)
else
    java -jar installer.jar --installServer
    args="libraries/net/minecraftforge/forge/$game-$loader/unix_args.txt"
    if [[ $kind == NeoForge ]]; then args="libraries/net/neoforged/neoforge/$loader/unix_args.txt"; fi
    test -s "$args"
    cp "$args" unix_args.txt
    files=(libraries unix_args.txt)
fi
test -d libraries
stage=$(mktemp -d "$root/.loader-XXXXXXXX")
echo "Runtime recovery directory $stage"
mkdir "$stage/previous"
cp -r -- "${files[@]}" "$stage/"
moved=()
rollback() {
    trap - EXIT
    set +e
    for f in "${moved[@]}"; do
        if [[ ! -e $stage/$f ]]; then mv -T "$root/$f" "$stage/$f"; fi
        if [[ -e $stage/previous/$f || -L $stage/previous/$f ]]; then mv -T "$stage/previous/$f" "$root/$f"; fi
    done
}
trap rollback EXIT
for f in "${files[@]}"; do
    moved+=("$f")
    if [[ -e $root/$f || -L $root/$f ]]; then mv -T "$root/$f" "$stage/previous/$f"; fi
    mv -T "$stage/$f" "$root/$f"
done
trap - EXIT
echo "$kind $loader installed for Minecraft $game"
