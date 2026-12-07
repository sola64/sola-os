fn main() {
    // PlayFair (FairPlay v3 des récepteurs AirPlay libres, licence GPL v3) : sert à la recopie de l'iPhone.
    cc::Build::new()
        .files(["playfair.c", "omg_hax.c", "modified_md5.c", "sap_hash.c", "hand_garble.c"].map(|f| format!("vendor/playfair/{f}")))
        .warnings(false)
        .compile("playfair");
    println!("cargo:rerun-if-changed=vendor/playfair");
    tauri_build::build()
}
