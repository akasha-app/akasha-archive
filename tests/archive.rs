mod archive {
    mod fixture;

    mod classification;
    mod discovery;
    mod filing;
    mod moves;
    #[cfg(unix)]
    mod permissions;
    mod refresh;
    mod retries;
    mod revisions;
    mod status;
}
