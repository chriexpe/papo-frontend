//! A message's GIF says whether this account already keeps it as a favourite: the owned GIF
//! remembers the sources it was saved from, including a second source with the same bytes.

use super::*;

#[test]
fn a_saved_gif_is_found_by_each_source_it_was_saved_from_while_it_is_a_favorite() -> Result {
    let f = Fixture::new(Config::default())?;
    f.run(async {
        let (session, other, _) = accounts(&f).await?;
        let expressions = session.expressions();
        // The same bytes behind an upload and a relayed embed, and an unrelated GIF.
        let uploaded = source(&f, &[&session, &other], 21, false).await?;
        let relayed = source(&f, &[&session], 21, true).await?;
        let unrelated = source(&f, &[&session], 22, false).await?;
        assert!(
            expressions
                .saved_owned_gif(uploaded.clone())
                .await?
                .is_none()
        );

        let owned = expressions
            .acquire_owned_gif(uploaded.clone(), "a.gif".into())
            .await?;
        let found = |source: &OwnedGifSource| {
            let source = source.clone();
            let expressions = session.expressions();
            async move {
                Ok::<_, Box<dyn std::error::Error>>(
                    expressions.saved_owned_gif(source).await?.map(|gif| gif.id),
                )
            }
        };
        assert_eq!(found(&uploaded).await?, Some(owned.id));
        assert_eq!(found(&relayed).await?, None);
        assert_eq!(found(&unrelated).await?, None);
        // Another account's library is its own.
        assert!(
            other
                .expressions()
                .saved_owned_gif(uploaded.clone())
                .await?
                .is_none()
        );

        // Saving the same bytes from the embed keeps one GIF that both sources find.
        let again = expressions
            .acquire_owned_gif(relayed.clone(), "b.gif".into())
            .await?;
        assert_eq!(again.id, owned.id);
        assert_eq!(found(&uploaded).await?, Some(owned.id));
        assert_eq!(found(&relayed).await?, Some(owned.id));

        expressions.favorite_owned_gif(owned.id, false).await?;
        assert_eq!(found(&uploaded).await?, None);
        assert_eq!(found(&relayed).await?, None);
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}
